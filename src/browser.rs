//! 브라우저 탭: 주소 칸, 뒤로·앞으로·새로 고침, 화면 크기, 그 아래 운영체제 웹뷰 한 장.
//!
//! macOS는 WKWebView, Windows는 WebView2, Linux는 WebKitGTK를 쓴다(wry).
//! 탭 하나가 페이지 하나다. 탭 묶음은 cozzle의 탭 줄이 맡는다.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_cn::webview::{WebFrame, WebView};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use smol::channel::unbounded;

use crate::app::key_badge;
use crate::key_hints::ShownHints;
use crate::i18n::tr;
use crate::linked_pages::{self, Page, Refused};
use crate::settings::{BrowserSettings, SearchEngine};
use crate::theme;

#[cfg(chromium)]
#[path = "browser_cef.rs"]
mod browser_cef;
#[cfg(chromium)]
pub use browser_cef::{close_pages as close_chromium_pages, open_pages as chromium_pages};
#[cfg(all(chromium, debug_assertions))]
pub use browser_cef::spare_layers as spare_chromium_layers;
#[cfg(any(not(target_os = "macos"), test))]
#[path = "browser_loads.rs"]
mod loads;
#[path = "browser_marks.rs"]
mod page_marks;
#[path = "browser_tools.rs"]
mod page_tools;

const BAR_HEIGHT: f32 = 32.;

/// cozzle's private page script (`browser_private.js`) with `post`, a JS expression for the function
/// that sends one message object to the app. A click in the page reports focus because gpui never
/// sees clicks on the system web view; only real clicks count, so a hidden tab or an agent's
/// synthetic click cannot take the keyboard from the terminal the user types in.
fn private_script(post: &str) -> String {
    include_str!("browser_private.js").replace("__COZZLE_POST__", post)
}

/// The script world of this system: WKContentWorld on macOS, a DevTools isolated world on Windows,
/// a WebKitGTK script world on Linux.
#[cfg(target_os = "macos")]
use crate::browser_world as world;
#[cfg(target_os = "windows")]
use crate::browser_world_win as world;
#[cfg(target_os = "linux")]
use crate::browser_world_gtk as world;

/// The sender in cozzle's world. Each system's world gives it the same message handler.
#[cfg(script_world)]
const WORLD_POST: &str = "((handler) => (message) => handler.postMessage(JSON.stringify(message)))(window.webkit.messageHandlers.cozzle)";

/// Turns one message from a script world into a notice. A login-world message is a submitted
/// sign-in; its body holds the password, so it is wiped as soon as it is read.
#[cfg(script_world)]
fn world_notice(private: bool, login: bool, body: String, frame_url: &str, main: bool) -> Option<Notice> {
    if login {
        let body = zeroize::Zeroizing::new(body);
        return sign_in(&body, frame_url, main).map(Notice::SignIn);
    }
    let from = if private {
        Source::Private { trusted: true }
    } else {
        Source::Page
    };
    let value = serde_json::from_str(&body).ok()?;
    route(&value, frame_url, main, from)
}

/// The sender for systems without script worlds: the secret is added with `+` so page code that
/// hooks JSON serialization never sees it, and the poster is taken before page scripts run.
#[cfg(any(not(script_world), test))]
fn secret_post(secret: &str) -> String {
    format!(
        "((post, stringify) => (message) => post('{{\"secret\":' + {secret} + ',\"m\":' + stringify(message) + '}}'))(window.ipc.postMessage.bind(window.ipc), JSON.stringify)",
        secret = serde_json::Value::from(format!("\"{secret}\""))
    )
}

/// Who sent a page message.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Source {
    /// cozzle's private script. `trusted`: from a separate script world, so no page could fake it.
    Private { trusted: bool },
    /// The page world (the passkey gate). Anything there can be faked by the page.
    Page,
}

/// The app cursor for a CSS cursor keyword (`auto` is resolved by the page script).
fn page_cursor(css: &str) -> CursorStyle {
    match css {
        "pointer" => CursorStyle::PointingHand,
        "text" => CursorStyle::IBeam,
        "vertical-text" => CursorStyle::IBeamCursorForVerticalLayout,
        "crosshair" => CursorStyle::Crosshair,
        "grab" => CursorStyle::OpenHand,
        "grabbing" => CursorStyle::ClosedHand,
        "not-allowed" | "no-drop" => CursorStyle::OperationNotAllowed,
        "alias" => CursorStyle::DragLink,
        "col-resize" => CursorStyle::ResizeColumn,
        "row-resize" => CursorStyle::ResizeRow,
        "ew-resize" => CursorStyle::ResizeLeftRight,
        "ns-resize" => CursorStyle::ResizeUpDown,
        "e-resize" => CursorStyle::ResizeRight,
        "w-resize" => CursorStyle::ResizeLeft,
        "n-resize" => CursorStyle::ResizeUp,
        "s-resize" => CursorStyle::ResizeDown,
        "nwse-resize" | "nw-resize" | "se-resize" => CursorStyle::ResizeUpLeftDownRight,
        "nesw-resize" | "ne-resize" | "sw-resize" => CursorStyle::ResizeUpRightDownLeft,
        _ => CursorStyle::Arrow,
    }
}

/// Whether the page's cursor applies at `at`: inside the page frame and not under a menu or
/// palette the app draws over it (`page_on_top`).
fn mouse_on_page(bounds: Bounds<Pixels>, at: Point<Pixels>, page_on_top: bool) -> bool {
    page_on_top && bounds.contains(&at)
}

/// The listener that steps in the history of a page when a side button of the mouse is pressed on it. It ends the event
/// there: gpui must not count the button as pressed on the page, or the page keeps every later click of the window.
#[cfg(target_os = "macos")]
fn step_with_side_button(
    page: WeakEntity<Browser>,
    bounds: Bounds<Pixels>,
    on_page: impl Fn(Bounds<Pixels>, Point<Pixels>) -> bool,
) -> impl Fn(&MouseDownEvent, DispatchPhase, &mut Window, &mut App) {
    move |event, phase, _, cx| {
        let MouseButton::Navigate(direction) = event.button else { return };
        if phase == DispatchPhase::Capture && on_page(bounds, event.position) {
            cx.stop_propagation();
            let back = direction == NavigationDirection::Back;
            page.update(cx, |page, cx| drop(page.go(back, cx))).ok();
        }
    }
}

/// Whether the native page is the topmost view under the mouse. GPUI cannot tell, as its hit test
/// stops at native content, so AppKit's own hit test answers.
#[cfg(target_os = "macos")]
fn page_on_top(page: &objc2::runtime::AnyObject) -> bool {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    // SAFETY: AppKit calls on the main thread, where GPUI paints and dispatches input.
    unsafe {
        let window: Option<Retained<AnyObject>> = msg_send![page, window];
        let Some(window) = window else { return false };
        let at: objc2_foundation::NSPoint = msg_send![&*window, mouseLocationOutsideOfEventStream];
        is_on_top(&window, page, at)
    }
}

/// Whether the topmost view at `at`, in the space of `window`, belongs to `page`.
#[cfg(target_os = "macos")]
fn is_on_top(
    window: &objc2::runtime::AnyObject,
    page: &objc2::runtime::AnyObject,
    at: objc2_foundation::NSPoint,
) -> bool {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    // SAFETY: AppKit calls on the main thread that only read the view tree.
    unsafe {
        let content: Option<Retained<AnyObject>> = msg_send![window, contentView];
        let Some(content) = content else { return false };
        // The window's frame view holds the app's views and the native page side by side.
        let frame: Option<Retained<AnyObject>> = msg_send![&*content, superview];
        let root = frame.unwrap_or(content);
        // `hitTest:` takes a point in the superview's space; the root has none, so window space.
        let hit: Option<Retained<AnyObject>> = msg_send![&*root, hitTest: at];
        hit.is_some_and(|view| msg_send![&*view, isDescendantOf: page])
    }
}

/// Turns one page message into a notice. Origins and addresses come from the frame that really
/// sent it (`frame_url`), never from the message. Private messages count only from the top-level
/// document; the page world may only report a blocked passkey request or a changed tool list, which
/// are harmless to fake.
fn route(value: &serde_json::Value, frame_url: &str, main: bool, from: Source) -> Option<Notice> {
    let kind = value["kind"].as_str()?;
    let trusted = match from {
        Source::Page => {
            return match kind {
                "passkey" => Some(Notice::Passkey(if value["reason"] == "unsigned" {
                    PasskeyBlock::Unsigned
                } else {
                    PasskeyBlock::Agent
                })),
                "tools" => Some(Notice::ToolsChanged),
                _ => None,
            };
        }
        Source::Private { .. } if !main => return None,
        Source::Private { trusted } => trusted,
    };
    match kind {
        "focus" => Some(Notice::PageFocused),
        "typed" => Some(Notice::Typed),
        "favicon" => Some(Notice::Favicon(origin_of(frame_url)?, page_favicon(value)?)),
        "loginform" => Some(Notice::LoginForm(
            crate::logins::origin_of(frame_url)?,
            value["present"].as_bool().unwrap_or(false),
        )),
        "userscripts" => Some(Notice::UserScripts(frame_url.to_owned())),
        "cursor" => Some(Notice::Cursor(page_cursor(value["cursor"].as_str()?))),
        // Only from the separate world: a page must not be able to stage a pick.
        "design" if trusted => {
            let mut pick = crate::browser_design::parse(&value["pick"])?;
            // Locality comes from the frame that really sent it, not from the page's own report.
            pick.local = crate::browser_design::local_page(frame_url);
            Some(Notice::Design(pick))
        }
        "key" | "mods" => {
            let mut key = page_key(value)?;
            key.trusted = trusted;
            Some(Notice::Key(key))
        }
        _ => None,
    }
}

/// 웹뷰 콜백이 보내는 소식. 콜백 안에서는 상태를 바로 고칠 수 없어 채널로 넘긴다.
enum Notice {
    /// 이동이 정해졌거나(모든 프레임) 맨 위 문서가 바뀌었다. 주소 칸은 실제로 연 문서 주소로 맞춘다.
    Moved,
    /// The main frame committed a new document.
    Committed,
    /// The page's web content process ended (memory pressure, long idle, crash); the page is blank.
    PageEnded,
    Title(String),
    /// (페이지 origin, PNG 바이트)
    Favicon(String, Vec<u8>),
    PageFocused,
    /// The page no longer gets the keys.
    #[cfg(target_os = "windows")]
    KeyboardLost,
    /// The user pressed a key in the page.
    Typed,
    /// The mouse cursor the page asks for where the mouse is.
    Cursor(CursorStyle),
    Key(PageKey),
    /// 문서를 다 읽은 페이지 주소. 맞는 사용자 스크립트를 넣는다.
    UserScripts(String),
    /// 운영체제 기본 브라우저로 열 주소.
    External(String),
    /// The page opened a new window (pop-up, `target=_blank`).
    Popup(NewWindow),
    /// More new windows than one page may open; this one was refused.
    PopupRefused { is_reported: bool },
    /// A window that a page opened called `window.close()`.
    Closed,
    /// (페이지 origin, 로그인 폼이 보이는지)
    LoginForm(String, bool),
    /// 패스키 요청을 막았다.
    Passkey(PasskeyBlock),
    /// The page's WebMCP tools may have changed; the app reads the list again.
    ToolsChanged,
    /// 페이지의 alert·confirm·prompt가 뜨거나 닫혔다(`js_dialogs`).
    Dialog,
    /// The user clicked an element in Design Mode.
    Design(crate::browser_design::Pick),
    /// From `login_capture.js` in the top-level document (login world only).
    #[cfg_attr(not(script_world), allow(dead_code))]
    SignIn(SignIn),
}

/// What `login_capture.js` saw the user do.
enum SignIn {
    Submitted(Submitted),
    /// A submit whose passwords do not agree, or a closed form. It takes the place of an older submit.
    Unclear,
    /// The submitted fields left a page that stayed.
    Worked,
    /// A new page shows a sign-up form that already holds this username: the site sent it back.
    SentBack(zeroize::Zeroizing<String>),
    /// The account typed on a step before the password; None when an agent may have typed it.
    Username(Option<TypedUsername>),
}

struct TypedUsername {
    origin: String,
    username: zeroize::Zeroizing<String>,
    at: std::time::Instant,
}

/// What a tab remembers of the user's sign-in. In memory only, and wiped when it is answered, too old or
/// left behind, or when the tab closes.
#[derive(Default)]
struct SignInMemory {
    /// Waiting for a sign that it worked.
    submitted: Option<Submitted>,
    /// Seems to have worked, and the store is reading the saved password to compare it. Its `url` is the
    /// page it led to.
    checking: Option<Submitted>,
    typed: Option<TypedUsername>,
    offer: Option<SaveOffer>,
}

impl SignInMemory {
    /// The newest submit counts, so a bar for an older one closes.
    fn submit(&mut self, submitted: Submitted, saved: &[crate::logins::Login]) {
        // A password typed into a field that looked like an account on an earlier step. A change also has
        // a current password, which the script does not send, so there only a saved name is sure.
        let is_saved = |name: &str| saved.iter().any(|l| l.origin == submitted.origin && l.username == name);
        self.typed.take_if(|t| {
            submitted.is_password(&t.username) || (submitted.form.is_change && !is_saved(&t.username))
        });
        self.cancel();
        self.submitted = Some(submitted);
    }

    /// Nothing to save after all, wherever the submit is by now.
    fn cancel(&mut self) {
        self.submitted = None;
        self.checking = None;
        self.offer = None;
    }

    /// The site refused the sign-up of `username` and sent its form back.
    fn sent_back(&mut self, username: &str) {
        self.checking.take_if(|s| s.username.as_str() == username);
        self.offer.take_if(|o| o.steps == 0 && o.username.as_str() == username);
    }

    /// The account of `submitted`, from every source (`logins::account_of`). The bar shows it in clear, so
    /// it is never one of the passwords: then the user fills it in.
    fn account_for(
        &self,
        submitted: &Submitted,
        saved: &[crate::logins::Login],
    ) -> Option<zeroize::Zeroizing<String>> {
        let earlier = self.typed.as_ref().filter(|t| t.origin == submitted.origin).map(|t| t.username.as_str());
        let account =
            crate::logins::account_of(&submitted.origin, &submitted.username, earlier, submitted.form, saved)?;
        let account = zeroize::Zeroizing::new(account);
        Some(if submitted.is_password(&account) { Default::default() } else { account })
    }

    /// The tab moved to `url` (`commit`: a new document). Returns the submit that led there.
    fn moved(&mut self, commit: bool, url: &str, now: std::time::Instant) -> Option<Submitted> {
        self.expire(now);
        if let Some(offer) = &mut self.offer
            && (commit || offer.url != url)
            && !offer.keeps(now.duration_since(offer.shown), url)
        {
            self.offer = None;
        }
        self.submitted.take_if(|s| commit || s.url != url)
    }

    /// Forgets a name typed on another site than `url`, and a submit that led to another one. After
    /// `moved`, whose submit may still need the name.
    fn leave_site(&mut self, url: &str) {
        let origin = crate::logins::origin_of(url);
        self.typed.take_if(|t| origin.as_ref() != Some(&t.origin));
        self.checking.take_if(|s| origin != crate::logins::origin_of(&s.url));
    }

    /// The user answers the bar: takes it, and forgets the rest.
    fn answer(&mut self) -> Option<SaveOffer> {
        std::mem::take(self).offer
    }

    /// Drops what is too old. Runs on a timer too, so nothing stays in a tab nobody touches.
    fn expire(&mut self, now: std::time::Instant) {
        self.submitted.take_if(|s| now.duration_since(s.at) >= SUBMIT_FRESH);
        self.checking.take_if(|s| now.duration_since(s.at) >= SUBMIT_FRESH);
        self.typed.take_if(|t| now.duration_since(t.at) >= REMEMBERED);
        self.offer.take_if(|o| now.duration_since(o.shown) >= REMEMBERED);
    }

}

/// A sign-in, sign-up or password change the user submitted, from `login_capture.js`. The password stays in app memory only and
/// is wiped on drop; it is never logged, dumped or sent to agents.
struct Submitted {
    origin: String,
    /// The tab's address at submit time, to tell when the page has moved on.
    url: String,
    username: zeroize::Zeroizing<String>,
    password: zeroize::Zeroizing<String>,
    form: crate::logins::Form,
    /// An agent acted on or scripted the document: the script sent no secrets.
    agent: bool,
    at: std::time::Instant,
}

impl Submitted {
    fn is_password(&self, name: &str) -> bool {
        !name.trim().is_empty() && self.password.trim() == name.trim()
    }
}

/// Reads a login-world message. Only https top-level documents count, and the origin comes from the
/// frame that really sent it.
#[cfg_attr(not(script_world), allow(dead_code))]
fn sign_in(body: &str, frame_url: &str, main: bool) -> Option<SignIn> {
    let serde_json::Value::Object(mut value) = serde_json::from_str(body).ok()? else {
        return None;
    };
    let origin = crate::logins::origin_of(frame_url).filter(|o| o.starts_with("https://"))?;
    if !main {
        return None;
    }
    let kind = value.get("kind")?.as_str()?.to_owned();
    // Moved out of the parsed value, so the only copy is wiped on drop.
    let mut text = |key: &str| match value.remove(key) {
        Some(serde_json::Value::String(text)) => zeroize::Zeroizing::new(text),
        _ => zeroize::Zeroizing::default(),
    };
    let (username, password) = (text("username"), text("password"));
    let is_short = username.chars().count() <= USERNAME_MAX;
    let username = zeroize::Zeroizing::new(if is_short { username.trim().to_owned() } else { String::new() });
    let at = std::time::Instant::now();
    let is = |key: &str| value.get(key) == Some(&serde_json::Value::Bool(true));
    let agent = is("agent");
    match kind.as_str() {
        "submitted" if agent || !password.is_empty() => Some(SignIn::Submitted(Submitted {
            origin,
            url: String::new(),
            username,
            password,
            form: crate::logins::Form { is_new: is("isNew"), is_change: is("isChange"), bare: is("bare") },
            agent,
            at,
        })),
        "unclear" => Some(SignIn::Unclear),
        "worked" => Some(SignIn::Worked),
        "sentback" => Some(SignIn::SentBack(username)),
        "username" => {
            Some(SignIn::Username((!username.is_empty()).then_some(TypedUsername { origin, username, at })))
        }
        _ => None,
    }
}

/// Whether an update can still be offered for a sign-in of `age` that ended on `before`, now that the store
/// answered and the tab is at `now`.
fn still_offered(age: std::time::Duration, before: &str, now: &str) -> bool {
    let site = crate::logins::origin_of(before);
    age <= SUBMIT_FRESH && site.is_some() && site == crate::logins::origin_of(now)
}

/// The save-password bar under the address bar.
struct SaveOffer {
    origin: String,
    /// What the username field on the bar holds.
    username: zeroize::Zeroizing<String>,
    /// The field, which goes away with the bar. None only in tests without a window.
    field: Option<(Entity<InputState>, Subscription)>,
    /// Usernames saved for the site, which tell a new login from an update.
    saved: Vec<String>,
    password: zeroize::Zeroizing<String>,
    url: String,
    /// How many pages of the site the user went on to since.
    steps: u32,
    shown: std::time::Instant,
    /// Why the last Save or Never failed. The bar stays with it, so a failure is never silent.
    error: Option<String>,
}

impl SaveOffer {
    fn kind(&self) -> crate::logins::Offer {
        crate::logins::Offer::of(&self.username, &self.saved)
    }

    /// Whether the bar stays when the tab moves to `url`. A sign-up may go on with steps of its own, such
    /// as a code from an e-mail.
    fn keeps(&mut self, age: std::time::Duration, url: &str) -> bool {
        let is_redirect = age <= OFFER_REDIRECTS;
        let is_same_page = self.url == url;
        self.url = url.to_owned();
        if is_redirect || is_same_page {
            return true;
        }
        self.steps += 1;
        let is_same_site = crate::logins::origin_of(url).as_ref() == Some(&self.origin);
        is_same_site && self.steps <= OFFER_STEPS
    }

    /// The bar after Save or Never: gone when it worked, kept with the reason when it failed.
    fn answered(self, result: Result<(), String>) -> Option<Self> {
        result.err().map(|error| Self {
            error: Some(error),
            ..self
        })
    }
}

/// The user saved or updated a password from the save bar, or saving failed. The app notes it.
pub struct LoginSaved {
    pub origin: String,
    pub username: String,
    pub updated: bool,
    pub error: Option<String>,
}

impl EventEmitter<LoginSaved> for Browser {}

/// A submit older than this when the page moves is not offered.
const SUBMIT_FRESH: std::time::Duration = std::time::Duration::from_secs(60);
/// Moves within this time after the bar shows are the sign-in's own redirects; later ones close it.
const OFFER_REDIRECTS: std::time::Duration = std::time::Duration::from_secs(5);
/// The bar stays for this many further pages of the same site.
const OFFER_STEPS: u32 = 2;
/// Saved accounts the bar names as choices; others can be typed.
const OFFER_CHOICES: usize = 3;
/// How long an open bar and a username typed before the password step are kept.
const REMEMBERED: std::time::Duration = std::time::Duration::from_secs(10 * 60);
/// Longer than any username or email address; more is not one.
const USERNAME_MAX: usize = 254;

/// 브라우저가 시작한 이동 하나. 에이전트 명령이 그 이동이 끝났는지·실패했는지 기다릴 때 쓴다.
pub struct Navigation {
    /// 이동을 시작했는지(뒤로 갈 페이지가 없으면 false).
    pub started: bool,
    /// 이동한 뒤 기대하는 주소. 같은 문서 안 이동(#)은 이 주소가 되면 끝난 것이다.
    pub expect: Option<String>,
    /// WKNavigation. 붙잡아 둬서 다른 이동이 같은 주소를 다시 쓰지 않게 한다.
    #[cfg(target_os = "macos")]
    pub(crate) handle: Option<objc2::rc::Retained<objc2::runtime::AnyObject>>,
    /// Its number in `Browser::loads`.
    #[cfg(not(target_os = "macos"))]
    request: u64,
}

/// A new window a page opened. The app gives it a browser tab in the same workspace.
pub struct NewWindow {
    /// The address the page asked for; empty for a blank window.
    pub url: String,
    /// The size of a pop-up; None for a plain new tab.
    pub size: Option<(f32, f32)>,
    /// The user or an agent acted in the page just before.
    pub by_user: bool,
    /// An agent did, as of when the page asked: on Windows it may get its tab a while later.
    pub by_agent: bool,
    /// The page itself, already linked to its opener. The app takes it out. None when it could not be
    /// linked: the tab then opens `url` by itself.
    pub page: std::cell::Cell<Option<LinkedPage>>,
}

impl NewWindow {
    /// A window the app opens as an unlinked tab.
    #[cfg(any(chromium, target_os = "linux"))]
    fn unlinked(url: String, by_agent: bool) -> Self {
        Self { url, size: None, by_user: true, by_agent, page: Default::default() }
    }
}

/// What a page did with windows, for the app to act on.
pub enum PopupEvent {
    Opened(Box<NewWindow>),
    Refused,
    /// This page closed itself.
    Closed,
    /// The buttons on the header of a pop-up over its opener.
    OpenAsTab,
    CloseClicked,
}

impl EventEmitter<PopupEvent> for Browser {}

/// 사용자가 열쇠 단추로 저장한 로그인 정보를 채웠다(그 사이트 origin). 앱이 알림 목록에 남긴다.
pub struct LoginFilled {
    pub origin: String,
    /// 채우지 못했으면 그 까닭.
    pub error: Option<String>,
}

impl EventEmitter<LoginFilled> for Browser {}

/// Design Mode: a note the user sent to the workspace's agent, or a pick refused because a saved
/// login was filled in the document.
pub enum Design {
    Send(String),
    Blocked,
    /// The organization's policy turned Design Mode off.
    Off,
}

impl EventEmitter<Design> for Browser {}

/// The picked element and the user's instruction field, shown under the address bar.
struct DesignCard {
    pick: crate::browser_design::Pick,
    input: Entity<InputState>,
    _enter: Subscription,
}

/// 내려받은 파일 한 건. 모든 탭이 같은 목록을 쓴다.
struct Download {
    url: String,
    path: std::path::PathBuf,
    /// None이면 아직 받는 중.
    ok: Option<bool>,
}

static DOWNLOADS: std::sync::Mutex<Vec<Download>> = std::sync::Mutex::new(Vec::new());

/// Notes a started download; the oldest drop off.
fn add_download(list: &mut Vec<Download>, download: Download) {
    list.push(download);
    let extra = list.len().saturating_sub(100);
    list.drain(..extra);
}

/// 최근 내려받기(오래된 것부터 최대 30건). `browser downloads`가 쓴다.
pub fn downloads_json() -> serde_json::Value {
    let list = DOWNLOADS.lock().unwrap_or_else(|e| e.into_inner());
    serde_json::Value::Array(
        list.iter()
            .rev()
            .take(30)
            .rev()
            .map(|d| {
                serde_json::json!({
                    "url": crate::app::one_line(&d.url, 200),
                    "path": d.path.display().to_string(),
                    "state": match d.ok { None => "downloading", Some(true) => "done", Some(false) => "failed" },
                })
            })
            .collect(),
    )
}

/// 패스키 요청을 막은 까닭. 주소 줄 아래에 짧게 알린다.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PasskeyBlock {
    /// A build without the passkey entitlement: any build not signed with a Developer ID,
    /// the current releases included.
    Unsigned,
    /// 에이전트가 다룬 페이지.
    Agent,
}

impl PasskeyBlock {
    fn message(self) -> &'static str {
        match self {
            PasskeyBlock::Unsigned => tr("browser.passkey.unsigned"),
            PasskeyBlock::Agent => tr("browser.passkey.agent"),
        }
    }
}

/// 이 앱이 아무 사이트의 패스키나 다룰 수 있는지. macOS는 Apple이 내주는 웹 브라우저 엔타이틀먼트가
/// 서명에 들어 있어야 웹뷰가 패스키 요청을 처리한다(macOS 13.3+). 다른 운영체제는 웹뷰에 맡긴다.
#[cfg(target_os = "macos")]
pub fn passkeys_available() -> bool {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        fn SecTaskCreateFromSelf(allocator: *const c_void) -> *const c_void;
        fn SecTaskCopyValueForEntitlement(
            task: *const c_void,
            entitlement: *const c_void,
            error: *mut *const c_void,
        ) -> *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFBooleanTrue: *const c_void;
        fn CFRelease(value: *const c_void);
    }

    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        let key = objc2_foundation::NSString::from_str(
            "com.apple.developer.web-browser.public-key-credential",
        );
        // SAFETY: 자기 프로세스의 서명 정보만 읽는다. NSString은 CFString과 같은 객체이고,
        // Copy·Create로 받은 값은 다 쓴 뒤 놓는다.
        unsafe {
            let task = SecTaskCreateFromSelf(std::ptr::null());
            if task.is_null() {
                return false;
            }
            let value = SecTaskCopyValueForEntitlement(
                task,
                objc2::rc::Retained::as_ptr(&key).cast(),
                std::ptr::null_mut(),
            );
            let on = !value.is_null() && value == kCFBooleanTrue;
            if !value.is_null() {
                CFRelease(value);
            }
            CFRelease(task);
            on
        }
    })
}

#[cfg(not(target_os = "macos"))]
pub fn passkeys_available() -> bool {
    true
}

/// Per-document marks where there is no separate script world (Linux). `document` counts
/// main-frame commits; a mark holds the count it was made in, so a new document clears it.
///
/// Both fail closed:
/// - A fill marks the document before its script runs, and only an answer that clearly says
///   nothing was filled (`ok: false`, which the fill script returns before touching any field)
///   takes the mark back. No answer, or one that does not parse, keeps it.
/// - A page restored from the back/forward cache fires no commit, so after any navigation in a tab
///   that ever had a fill, the document counts as filled until the next commit. Marking a flag in
///   the page instead would be readable and forgeable by page scripts in the shared world, and
///   switching off the cache is engine-specific; this costs at most a blocked `eval` on a page
///   reached by a same-document or history move, until it reloads.
#[derive(Default)]
pub struct DocMarks {
    document: std::sync::atomic::AtomicU64,
    filled: std::sync::atomic::AtomicU64,
    scripted: std::sync::atomic::AtomicU64,
    ever_filled: AtomicBool,
    uncertain: AtomicBool,
    ever_scripted: AtomicBool,
    scripted_uncertain: AtomicBool,
}

#[cfg_attr(script_world, allow(dead_code))]
impl DocMarks {
    // Stored as document + 1 so 0 means never.
    fn now(&self) -> u64 {
        self.document.load(Ordering::SeqCst) + 1
    }
    /// A main-frame commit: a new document.
    fn committed(&self) {
        self.uncertain.store(false, Ordering::SeqCst);
        self.scripted_uncertain.store(false, Ordering::SeqCst);
        self.document.fetch_add(1, Ordering::SeqCst);
    }
    /// Any navigation request, including back and forward. See the type comment.
    fn navigating(&self) {
        if self.ever_filled.load(Ordering::SeqCst) {
            self.uncertain.store(true, Ordering::SeqCst);
        }
        // Same for page scripts: a cached page an agent ran `eval` on must not get a fill.
        if self.ever_scripted.load(Ordering::SeqCst) {
            self.scripted_uncertain.store(true, Ordering::SeqCst);
        }
    }
    /// Right before the fill script runs. The returned token goes to `fill_answered`.
    fn fill_started(&self) -> u64 {
        let token = self.now();
        self.ever_filled.store(true, Ordering::SeqCst);
        self.filled.store(token, Ordering::SeqCst);
        token
    }
    /// The fill script's answer. Only a clear `ok: false` takes back this fill's mark.
    fn fill_answered(&self, token: u64, answer: &str) {
        if wrote_nothing(answer) {
            let _ = self
                .filled
                .compare_exchange(token, 0, Ordering::SeqCst, Ordering::SeqCst);
        }
    }
    fn mark_scripted(&self) {
        self.ever_scripted.store(true, Ordering::SeqCst);
        self.scripted.store(self.now(), Ordering::SeqCst);
    }
    fn filled(&self) -> bool {
        self.uncertain.load(Ordering::SeqCst) || self.filled.load(Ordering::SeqCst) == self.now()
    }
    fn scripted(&self) -> bool {
        self.scripted_uncertain.load(Ordering::SeqCst)
            || self.scripted.load(Ordering::SeqCst) == self.now()
    }
}

/// 채움 여부를 읽는 떨어진 세계 스크립트. 한 스크립트라 채우기(login_fill.js)와 섞여 돌지 않는다.
#[cfg_attr(not(script_world), allow(dead_code))]
fn filled_check_script(scripted: bool) -> &'static str {
    if scripted {
        "window.__cozzleScripted = true; String(window.__cozzleFilled === true)"
    } else {
        "String(window.__cozzleFilled === true)"
    }
}

/// WebKit이 돌려준 JavaScript 결과를 JSON 글로. 문자열·수·참거짓·null·배열·객체는 그대로,
/// JSON에 없는 값(NaN·무한대·날짜 등)은 null이나 설명 글로 바꾼다. 어떤 값이어도 패닉하지 않는다.
#[cfg(target_os = "macos")]
unsafe fn js_value_json(value: &objc2::runtime::AnyObject) -> String {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::NSString;
    let is = |name: &str| {
        AnyClass::get(&std::ffi::CString::new(name).unwrap_or_default())
            .is_some_and(|c| unsafe { msg_send![value, isKindOfClass: c] })
    };
    let description = || -> String {
        let text: Option<Retained<NSString>> = unsafe { msg_send![value, description] };
        text.map(|t| t.to_string()).unwrap_or_default()
    };
    if is("NSNull") {
        return "null".into();
    }
    if is("NSString") {
        return serde_json::Value::String(description()).to_string();
    }
    if is("NSNumber") {
        let kind: *const std::ffi::c_char = unsafe { msg_send![value, objCType] };
        let kind = if kind.is_null() {
            Vec::new()
        } else {
            unsafe { std::ffi::CStr::from_ptr(kind) }.to_bytes().to_vec()
        };
        if kind == b"c" || kind == b"B" {
            let b: Bool = unsafe { msg_send![value, boolValue] };
            return b.as_bool().to_string();
        }
        let n: f64 = unsafe { msg_send![value, doubleValue] };
        return serde_json::Number::from_f64(n).map_or("null".into(), |n| n.to_string());
    }
    if is("NSArray") || is("NSDictionary") {
        let Some(json) = AnyClass::get(c"NSJSONSerialization") else {
            return "null".into();
        };
        // 검사를 먼저 해야 한다. 맞지 않는 값을 바꾸려 하면 예외가 나 앱이 끝난다.
        let valid: Bool = unsafe { msg_send![json, isValidJSONObject: value] };
        if valid.as_bool() {
            let data: Option<Retained<AnyObject>> = unsafe {
                msg_send![json, dataWithJSONObject: value, options: 0usize, error: std::ptr::null_mut::<*mut AnyObject>()]
            };
            if let Some(data) = data {
                let len: usize = unsafe { msg_send![&*data, length] };
                let bytes: *const u8 = unsafe { msg_send![&*data, bytes] };
                if !bytes.is_null() {
                    let slice = unsafe { std::slice::from_raw_parts(bytes, len) };
                    return String::from_utf8_lossy(slice).into_owned();
                }
            }
        }
        // JSON으로 못 바꾸는 배열·객체(NaN을 품거나 자기 자신을 가리키는 것)는 설명 글도 만들지 않는다.
        // 자기를 품은 객체의 설명은 끝없이 돌아 앱이 멈춘다.
        return serde_json::Value::String("[unserializable]".into()).to_string();
    }
    serde_json::Value::String(description()).to_string()
}

/// Tells the sign-in capture (login world) that an agent acted in the document.
#[cfg(script_world)]
const AGENT_ACTED_SCRIPT: &str = "window.__cozzleActed = true; 'ok'";


/// 에이전트 명령 직전에 페이지에 알린다. 그 뒤로는 사용자가 직접 누르기 전까지 패스키 요청을 막고,
/// `script`(에이전트가 보낸 스크립트)면 그 문서가 끝날 때까지 막는다(browser_passkeys.js).
fn agent_mark_script(script: bool) -> String {
    format!("window.__cozzleAgent && window.__cozzleAgent({script});")
}

/// 페이지 안에서 누른 키. 웹뷰가 키보드를 쥐고 있어 앱이 직접 받지 못한 것.
#[derive(Clone, Debug, Default)]
pub struct PageKey {
    /// 보조 키만 바뀐 것이면 비어 있다.
    pub key: Option<String>,
    pub cmd: bool,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
    /// Sent from cozzle's separate script world, so a page cannot have faked it. Untrusted keys may
    /// run only harmless shortcuts (`shortcuts::safe_from_page`).
    pub trusted: bool,
}

impl EventEmitter<PageKey> for Browser {}

/// 파비콘 base64 최대 길이와 그림 최대 변. 페이지가 큰 그림으로 메모리를 채우지 못하게 한다.
const MAX_FAVICON_BASE64: usize = 64 * 1024;
const MAX_FAVICON_SIDE: u32 = 256;

/// A private script message signed with this tab's secret (systems without script worlds).
#[cfg_attr(script_world, allow(dead_code))]
fn page_message(body: &str, secret: &str) -> Option<serde_json::Value> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    (value["secret"].as_str() == Some(secret)).then(|| value["m"].clone())
}

/// `{kind:'favicon', png:'<base64>'}`이면 PNG 바이트. 너무 크거나 PNG가 아니면 None.
fn page_favicon(value: &serde_json::Value) -> Option<Vec<u8>> {
    if value["kind"] != "favicon" {
        return None;
    }
    let text = value["png"].as_str()?;
    if text.len() > MAX_FAVICON_BASE64 {
        return None;
    }
    let png = base64_decode(text)?;
    // PNG 서명 8바이트, IHDR 길이·이름 8바이트 뒤에 너비·높이.
    if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" || &png[12..16] != b"IHDR" {
        return None;
    }
    let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    (side(16) <= MAX_FAVICON_SIDE && side(20) <= MAX_FAVICON_SIDE).then_some(png)
}

/// 주소의 origin(`scheme://host[:port]`).
fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    (!host.is_empty()).then(|| format!("{scheme}://{host}"))
}

/// The JS condition user scripts run under, or None when the tab has left the page that asked.
/// `asked` is the address the document was requested with and `now` the document address at
/// injection time (it follows `history.replaceState`, so a single-page app that rewrites its address
/// before DOMContentLoaded still gets its scripts; `@match` is checked against `now`).
/// Web pages compare origins, since the address may change again within the page; other pages
/// (file://) have no usable origin and compare the whole address.
fn user_script_guard(asked: &str, now: &str) -> Option<String> {
    let web = |u: &str| {
        let lower = u.to_ascii_lowercase();
        lower.starts_with("https://") || lower.starts_with("http://")
    };
    if web(asked) && web(now) {
        let origin = origin_of(now)?;
        (origin_of(asked)? == origin).then(|| {
            format!(
                "location.origin === {}",
                serde_json::Value::from(origin.as_str())
            )
        })
    } else {
        (asked.split('#').next() == now.split('#').next())
            .then(|| format!("location.href === {}", serde_json::Value::from(now)))
    }
}

/// 주소가 그 origin의 페이지인지. `https://a.b`는 `https://a.b.c`와 다르다.
fn same_origin(url: &str, origin: &str) -> bool {
    url.strip_prefix(origin)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#']))
}

/// 표준 base64를 푼다. 잘못된 글자가 있으면 None.
pub(crate) fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut buffer, mut bits) = (0u32, 0);
    for byte in text.bytes().filter(|b| *b != b'=') {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

pub(crate) fn page_key(value: &serde_json::Value) -> Option<PageKey> {
    let flag = |name: &str| value[name].as_bool().unwrap_or(false);
    Some(PageKey {
        key: (value["kind"] == "key")
            .then(|| value["key"].as_str().map(str::to_owned))
            .flatten(),
        cmd: flag("cmd"),
        shift: flag("shift"),
        alt: flag("alt"),
        ctrl: flag("ctrl"),
        trusted: false,
    })
}

/// 페이지를 어떤 화면 크기로 볼지.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Device {
    /// 탭을 꽉 채운다.
    Fit,
    Mobile,
    Tablet,
    Pc,
    Tv,
}

impl Device {
    pub const ALL: [Device; 5] = [
        Device::Fit,
        Device::Mobile,
        Device::Tablet,
        Device::Pc,
        Device::Tv,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Device::Fit => tr("browser.device.fit"),
            Device::Mobile => tr("browser.device.mobile"),
            Device::Tablet => tr("browser.device.tablet"),
            Device::Pc => "PC 1440×900",
            Device::Tv => "TV 1920×1080",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Device::Fit => "maximize",
            Device::Mobile => "smartphone",
            Device::Tablet => "tablet",
            Device::Pc => "monitor",
            Device::Tv => "tv",
        }
    }

    /// CSS 픽셀 크기. 맞춤은 없다.
    pub fn size(self) -> Option<(f32, f32)> {
        match self {
            Device::Fit => None,
            Device::Mobile => Some((390., 844.)),
            Device::Tablet => Some((820., 1180.)),
            Device::Pc => Some((1440., 900.)),
            Device::Tv => Some((1920., 1080.)),
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "fit" | "맞춤" => Device::Fit,
            "mobile" | "모바일" => Device::Mobile,
            "tablet" | "태블릿" => Device::Tablet,
            "pc" | "desktop" => Device::Pc,
            "tv" => Device::Tv,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Device::Fit => "fit",
            Device::Mobile => "mobile",
            Device::Tablet => "tablet",
            Device::Pc => "pc",
            Device::Tv => "tv",
        }
    }

    fn next(self) -> Self {
        let i = Self::ALL.iter().position(|d| *d == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// 기기 화면을 페이지 칸에 넣을 배율과 그린 크기. 칸보다 크면 줄이고, 키우지는 않는다.
pub fn fit(device: (f32, f32), area: (f32, f32)) -> (f32, f32, f32) {
    let scale = (area.0 / device.0).min(area.1 / device.1).min(1.);
    (scale, device.0 * scale, device.1 * scale)
}

/// The web view size of a hidden tab, at the unscaled page zoom: nothing fits it into a pane, so
/// the page's CSS size is exactly the device's. Fit takes `pane` (the last drawn page area) when
/// given, else keeps whatever size the page has.
fn hidden_page_size(device: Device, zoom: f64, pane: Option<(f32, f32)>) -> Option<(f64, f64)> {
    match device.size() {
        Some((w, h)) => Some((f64::from(w) * zoom, f64::from(h) * zoom)),
        None => pane
            .filter(|(w, h)| *w >= 1. && *h >= 1.)
            .map(|(w, h)| (f64::from(w), f64::from(h))),
    }
}

/// The page's CSS width: the device's, or for Fit the pane's at the page zoom. None before a Fit
/// tab was ever drawn.
fn viewport_width(device: Device, area_width: f32, zoom: f64) -> Option<f32> {
    match device.size() {
        Some((w, _)) => Some(w),
        None if area_width > 0. => Some((f64::from(area_width) / zoom) as f32),
        None => None,
    }
}

/// The engine that draws a tab's page. Every place that touches the page matches it, so an engine
/// cannot be added without saying what each of them does.
enum PageView {
    /// The operating system's web view.
    System(Entity<WebView>),
    /// The optional Chromium engine (`cef_runtime`).
    #[cfg(chromium)]
    Chromium(browser_cef::CefPage),
}

pub struct Browser {
    view: PageView,
    address: Entity<InputState>,
    focus: FocusHandle,
    title: Option<String>,
    /// 페이지 파비콘(PNG)과 그 페이지 origin. 주소가 다른 origin으로 바뀌면 쓰지 않는다.
    /// 주소 소식은 iframe 이동에도 와서, 그때 지우면 파비콘이 사라진 채 남는다.
    favicon: Option<(String, Arc<Image>)>,
    /// The last address the web view reported. Kept for when its page process ends and the web view
    /// reports no address, so the address bar and saved tabs keep it and the page can be reloaded.
    last_url: String,
    /// Drawings (`browser draw`) on the page at `drawn_at`, saved with the tab and drawn again when
    /// that page loads anew (reload, restart). Moving to another page drops them.
    drawings: Vec<serde_json::Value>,
    drawn_at: String,
    /// The page process ended while the tab was hidden; reload when it is shown.
    page_ended: bool,
    /// When this tab last reloaded a lost page, for the loop guard (`may_reload_lost_page`).
    lost_reloads: Vec<std::time::Instant>,
    /// A redraw is queued to see whether the page finished loading.
    loading_redraw: bool,
    shown: bool,
    device: Device,
    device_menu: bool,
    /// The page's mouse cursor. The app sets the cursor after every redraw, so it must know it.
    cursor: CursorStyle,
    /// 지난번에 그린 페이지 칸 크기. 기기 크기를 맞출 때 쓴다.
    area: Rc<Cell<(f32, f32)>>,
    zoom: f64,
    /// 설정의 확대 비율. 기기 크기에 맞춘 배율에 곱한다.
    base_zoom: f64,
    search: SearchEngine,
    /// 새 창 링크를 운영체제 브라우저로 열지. 웹뷰 콜백이 읽어서 Arc다.
    external_links: Arc<AtomicBool>,
    /// 사용자·에이전트가 연 로컬 파일의 폴더 주소. 웹뷰 콜백은 이 안의 file:// 이동만 허락한다.
    file_root: Arc<Mutex<Option<String>>>,
    /// 주소 칸을 누른 순간 포커스가 없었으면 손을 뗄 때 주소 전체를 고른다.
    select_address_on_up: bool,
    /// The user typed in the address field since it last showed the page address.
    address_edited: bool,
    /// The user clicked or typed in the page or its address field since the tab was made.
    pub touched: bool,
    /// Address of the page whose login form shows.
    pub login_form: Option<String>,
    /// The held modifier whose shortcuts show on the buttons.
    hints: Option<ShownHints>,
    /// 지금 페이지에 로그인 폼이 보일 때, 그 origin에 저장한 로그인들. 있으면 주소 줄에 열쇠 단추를 띄운다.
    logins: Vec<crate::logins::Login>,
    /// 로그인이 여럿이라 고를 아이디를 주소 줄에 펼쳤는지.
    login_menu: bool,
    /// 막은 패스키 요청 알림. 닫거나 외부 브라우저로 열면 지운다.
    passkey_notice: Option<PasskeyBlock>,
    /// WebMCP tools of the page, for the address bar badge.
    page_tools: page_tools::PageTools,
    page_marks: page_marks::PageMarks,
    /// Agent login requests waiting for the user, oldest first; the card shows the first.
    login_asks: LoginAsks,
    /// 페이지 대화상자 카드에 키 입력을 받는 자리.
    #[cfg(page_dialogs)]
    dialog_focus: FocusHandle,
    /// 지금 보이는 페이지 대화상자 카드.
    #[cfg(page_dialogs)]
    dialog: Option<DialogCard>,
    /// Design Mode is on: hovering outlines, a click picks instead of reaching the page.
    design: bool,
    design_card: Option<DesignCard>,
    /// Without a separate script world the filled and eval marks live here, per document.
    #[cfg(not(script_world))]
    marks: Arc<DocMarks>,
    page: Rc<Page>,
    registered: Option<crate::browser_popup::Registered>,
    #[cfg(target_os = "windows")]
    keyboard: Rc<crate::browser_popup::Keyboard>,
    /// When it last took over the keyboard (`take_keyboard`).
    #[cfg(target_os = "windows")]
    took_keyboard: Cell<Option<Instant>>,
    /// Which script contexts of the page are cozzle's.
    #[cfg(target_os = "windows")]
    contexts: Rc<std::cell::RefCell<crate::browser_devtools::Contexts>>,
    /// The page size the opener asked for, when this is a pop-up.
    popup_size: Option<(f32, f32)>,
    /// The pop-up drawn over this page.
    panel: Option<WeakEntity<Browser>>,
    /// This page is drawn over the page that opened it.
    is_panel: bool,
    /// When this page last asked for more new windows than it may open.
    popup_refused: Option<Instant>,
    /// The web view's load events, for commands that wait for their own load.
    #[cfg(not(target_os = "macos"))]
    loads: Rc<std::cell::RefCell<loads::Loads>>,
    /// The named session of the tab (None: the default one), for the first load of its store.
    #[cfg(not(target_os = "macos"))]
    session: Option<String>,
    sign_in: SignInMemory,
    /// When an agent last acted on the tab: a move after that may be the agent's.
    agent_acted: Cell<Option<Instant>>,
    /// How many times a saved login was put into this tab, for reads that overlap a fill.
    fills: u64,
    _pump: Task<()>,
    _address: Subscription,
}

/// What the callbacks of a page share with its tab.
struct Links {
    notices: smol::channel::Sender<Notice>,
    inbox: smol::channel::Receiver<Notice>,
    external_links: Arc<AtomicBool>,
    file_root: Arc<Mutex<Option<String>>>,
    page: Rc<Page>,
    #[cfg(not(script_world))]
    marks: Arc<DocMarks>,
    #[cfg(not(script_world))]
    secret: String,
}

impl Links {
    fn new(external_links: bool, page: Rc<Page>) -> Self {
        let (notices, inbox) = unbounded();
        Self {
            notices,
            inbox,
            external_links: Arc::new(AtomicBool::new(external_links)),
            file_root: Arc::default(),
            page,
            #[cfg(not(script_world))]
            marks: Arc::default(),
            #[cfg(not(script_world))]
            secret: crate::ipc::token(),
        }
    }

    /// Adds cozzle's page scripts and callbacks to a new web view.
    fn attach_to<'a>(&self, builder: wry::WebViewBuilder<'a>) -> wry::WebViewBuilder<'a> {
        let titles = self.notices.clone();
        // The web view's own message channel: everything without script worlds, the page world's
        // passkey notices on Windows (Linux and macOS have a page world handler for those).
        #[cfg(any(not(script_world), target_os = "windows"))]
        let clicks = self.notices.clone();
        #[cfg(not(script_world))]
        let secret = self.secret.clone();
        let builder = builder
            // wry focuses a new web view by default (WebView2 MoveFocus, GTK grab_focus), which
            // took the keyboard from the user's pane whenever an agent opened a tab.
            .with_focused(false)
            .with_initialization_script(
                crate::page_reader::runtime(),
            )
            // 패스키 문지기는 iframe에도 넣는다. 에이전트가 프레임을 빌려 건너뛰지 못하게.
            .with_initialization_script_for_main_only(
                include_str!("browser_passkeys.js").replace(
                    "__COZZLE_PASSKEYS__",
                    if passkeys_available() { "1" } else { "0" },
                ),
                false,
            )
            // WebMCP `document.modelContext`. 사이트가 도구를 등록하려면 페이지 세계에 있어야 하고,
            // 같은 origin iframe 도구도 보이게 모든 프레임에 넣는다. 비밀값은 넣지 않는다.
            .with_initialization_script_for_main_only(
                include_str!("browser_webmcp.js"),
                false,
            );
        // Without script worlds the private script shares the page world, signs its messages
        // with a secret, and its keys count as untrusted (`PageKey::trusted`).
        #[cfg(not(script_world))]
        let builder = builder
            .with_initialization_script(private_script(&secret_post(&secret)))
            .with_ipc_handler(move |request| {
                let body = request.body();
                let uri = request.uri().to_string();
                let notice = match page_message(body, &secret) {
                    Some(value) => route(&value, &uri, true, Source::Private { trusted: false }),
                    None => serde_json::from_str(body)
                        .ok()
                        .and_then(|value| route(&value, &uri, true, Source::Page)),
                };
                if let Some(notice) = notice {
                    clicks.try_send(notice).ok();
                }
            });
        // On Windows cozzle's script runs in the DevTools world (`browser_world_win`); the
        // web view's own channel carries only the page world's passkey notices.
        #[cfg(target_os = "windows")]
        let builder = builder.with_ipc_handler(move |request| {
            let notice = serde_json::from_str(request.body()).ok().and_then(|value| {
                route(&value, &request.uri().to_string(), true, Source::Page)
            });
            if let Some(notice) = notice {
                clicks.try_send(notice).ok();
            }
        });
        // On Linux `watch_moves` asks.
        #[cfg(not(target_os = "linux"))]
        let builder = {
            let (decide, loaded) = (self.decides(), self.loaded());
            let decide = move |url: String| {
                #[cfg(target_os = "macos")]
                let frame = crate::browser_nav::deciding();
                #[cfg(not(target_os = "macos"))]
                let frame = Frame::default();
                decide(&url, &frame)
            };
            builder.with_navigation_handler(decide).with_on_page_load_handler(move |event, url| loaded(event, &url))
        };
        builder
            .with_document_title_changed_handler(move |title| {
                titles.try_send(Notice::Title(title)).ok();
            })
            // 내려받기는 운영체제 내려받기 폴더에 둔다(같은 이름이면 번호를 붙인다).
            .with_download_started_handler(|url, path| {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir).ok();
                }
                let mut list = DOWNLOADS.lock().unwrap_or_else(|e| e.into_inner());
                add_download(&mut list, Download {
                    url,
                    path: path.clone(),
                    ok: None,
                });
                true
            })
            .with_download_completed_handler(|url, _, ok| {
                let mut list = DOWNLOADS.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(d) = list
                    .iter_mut()
                    .rev()
                    .find(|d| d.url == url && d.ok.is_none())
                {
                    d.ok = Some(ok);
                }
            })
    }

    /// Whether the page may go to an address, for the engine to ask before each move.
    fn decides(&self) -> impl Fn(&str, &Frame) -> bool + use<> {
        let (notices, root, page) = (self.notices.clone(), self.file_root.clone(), self.page.clone());
        #[cfg(not(script_world))]
        let marks = self.marks.clone();
        move |url, frame| {
            let root = root.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if !may_navigate(url, root.as_deref(), frame) {
                return false;
            }
            #[cfg(not(script_world))]
            marks.navigating();
            // A frame that moves and a new window leave the document in place.
            if frame.main && !frame.is_new_window {
                page.allow_move(frame.is_history);
            }
            notices.try_send(Notice::Moved).ok();
            true
        }
    }

    /// Takes in that the main frame committed a document (`Started`) or finished loading it.
    fn loaded(&self) -> impl Fn(wry::PageLoadEvent, &str) + use<> {
        let (notices, root, page) = (self.notices.clone(), self.file_root.clone(), self.page.clone());
        #[cfg(not(script_world))]
        let marks = self.marks.clone();
        move |event, url| {
            if matches!(event, wry::PageLoadEvent::Started) {
                // A new document: counted here, synchronously, so no fill can slip between.
                #[cfg(not(script_world))]
                marks.committed();
                page.new_document();
                notices.try_send(Notice::Committed).ok();
            }
            // Once the top document is a web page it may no longer open local files, so no page can move to file://.
            // The first about:blank of a new tab can come late, while the tab opens a file, so it changes nothing.
            if is_browsable(url) && !url.eq_ignore_ascii_case("about:blank") {
                *root.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
            notices.try_send(Notice::Moved).ok();
        }
    }
}

/// A page the engine made inside `window.open`, on its way to the app, which makes its tab.
#[cfg(target_os = "macos")]
pub type LinkedPage = dispatch2::MainThreadBound<MadePage>;
/// The same on Linux, where every page comes this way (`Browser::open`).
#[cfg(target_os = "linux")]
pub struct LinkedPage {
    view: WebView,
    links: Links,
    watched: Watched,
    size: Option<(f32, f32)>,
    session: Option<String>,
}
/// A window that a page asked for. The page waits until the app has made its tab.
#[cfg(target_os = "windows")]
pub struct LinkedPage {
    request: crate::browser_popup::Request,
    links: Links,
    opener: Rc<Page>,
    asked: Instant,
    session: Option<String>,
    size: Option<(f32, f32)>,
}
/// A new window opens in the default browser or a cozzle tab, as the setting says. A window of the system would be
/// out of reach of the tab strip and of agent commands. `open_window` links the page to its opener.
#[cfg(any(chromium, target_os = "linux"))]
fn new_window(url: String, external_links: bool, by_agent: bool) -> Option<Notice> {
    let is_web = url.starts_with("https://") || url.starts_with("http://");
    if is_web && external_links {
        Some(Notice::External(url))
    } else if is_web || url == "about:blank" || url.is_empty() {
        Some(Notice::Popup(NewWindow::unlinked(url, by_agent)))
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
pub struct MadePage {
    view: MadeView,
    links: Links,
    registered: crate::browser_popup::Registered,
    size: Option<(f32, f32)>,
}

#[cfg(target_os = "macos")]
enum MadeView {
    System(wry::WebView),
    #[cfg(chromium)]
    Chromium(browser_cef::CefPage),
}

/// Whether the window that a page asks for may open here. The app hears why when it may not.
fn admit_window(
    opener: &Page,
    url: &str,
    frame: &Frame,
    is_popup: bool,
    by_user: bool,
    external_links: bool,
    notices: &smol::channel::Sender<Notice>,
) -> bool {
    let is_web = url.starts_with("https://") || url.starts_with("http://");
    // A pop-up stays here also when links go to the default browser: a sign-in answers its opener.
    if is_web && external_links && !is_popup {
        notices.try_send(Notice::External(url.to_owned())).ok();
        return false;
    }
    let is_allowed = url.is_empty() || may_navigate(url, None, frame);
    if !is_allowed {
        return false;
    }
    let has_room = opener.may_open(is_counted(is_popup, by_user));
    if !has_room {
        notices.try_send(Notice::PopupRefused { is_reported: opener.may_report() }).ok();
    }
    has_room
}

/// Engines let pages open windows without a click. Those count like pop-ups.
fn is_counted(is_popup: bool, by_user: bool) -> bool {
    is_popup || !by_user
}

/// Hooks up what wry does not offer: failed loads, cozzle's script worlds and new windows.
#[cfg(target_os = "macos")]
fn watch_page(webview: &objc2::runtime::AnyObject, links: &Links) -> crate::browser_popup::Registered {
    use objc2::Message as _;
    let (ended, closed) = (links.notices.clone(), links.notices.clone());
    let (world_notices, popups) = (links.notices.clone(), links.notices.clone());
    let external = links.external_links.clone();
    crate::browser_nav::attach(webview, move || {
        ended.try_send(Notice::PageEnded).ok();
    });
    let js = private_script(WORLD_POST);
    crate::browser_world::install(webview, &js, include_str!("login_capture.js"), move |m| {
        if let Some(notice) = world_notice(m.private, m.login, m.body, &m.frame_url, m.main) {
            world_notices.try_send(notice).ok();
        }
    });
    let weak = objc2::rc::Weak::from_retained(&webview.retain());
    let (marked, moving) = (weak.clone(), weak.clone());
    links.page.attach(crate::linked_pages::Engine {
        address: Box::new(move || {
            weak.load().and_then(|webview| crate::browser_nav::committed_url(&webview)).unwrap_or_default()
        }),
        is_moving: Box::new(move || moving.load().is_some_and(|webview| crate::browser_nav::is_moving(&webview))),
        mark_agent: Box::new(move |script| {
            if let Some(webview) = marked.load() {
                drop(run_script_in(&webview, &agent_mark_script(script)));
                drop(run_in_world(&webview, AGENT_ACTED_SCRIPT, world::LOGIN_WORLD));
            }
        }),
    });
    let page = links.page.clone();
    let callbacks = crate::browser_popup::Callbacks {
        open: Box::new(move |asked| open_window(&page, asked, external.load(Ordering::Relaxed), &popups)),
        closed: Box::new(move || {
            closed.try_send(Notice::Closed).ok();
        }),
    };
    crate::browser_popup::register(webview, links.page.clone(), callbacks)
}

/// Makes the page of a new window, or refuses it with None. Runs inside the page's `window.open`, where gpui may
/// be in use further up the stack, so it leaves the tab to the app (`Browser::adopt`).
#[cfg(target_os = "macos")]
fn open_window(
    opener: &Page,
    asked: crate::browser_popup::NewPage,
    external_links: bool,
    notices: &smol::channel::Sender<Notice>,
) -> Option<objc2::rc::Retained<objc2::runtime::AnyObject>> {
    use objc2::Message as _;
    use wry::{WebViewBuilderExtMacos as _, WebViewExtMacOS as _};
    let mtm = objc2::MainThreadMarker::new()?;
    let url = asked.url;
    if !admit_window(opener, &url, &asked.frame, asked.is_popup, asked.by_user, external_links, notices) {
        return None;
    }
    let parent = asked.opener.downcast_ref::<objc2_app_kit::NSView>()?.window()?;
    let parent = AppView(gpui_view(&parent)?.downcast::<objc2_app_kit::NSView>().ok()?);
    // The opener's own controller holds handlers of the same names, and WebKit throws on a second one.
    // SAFETY: WebKit's public API on the main thread.
    unsafe { asked.config.setUserContentController(&objc2_web_kit::WKUserContentController::new(mtm)) };
    let size = asked.is_popup.then(|| popup_size(asked.size));
    let links = Links::new(external_links, opener.open(is_counted(asked.is_popup, asked.by_user), asked.has_opener));
    // Out of sight until its tab draws it.
    let (w, h) = park_size(size.map(|(w, h)| (f64::from(w), f64::from(h))), (0., 0.), (0., 0.), None);
    let built = keep_focus(None, || {
        let builder = wry::WebViewBuilder::new().with_webview_configuration(asked.config);
        links.attach_to(builder).with_bounds(parked_bounds(w, h)).build_as_child(&parent)
    });
    let view = match built {
        Ok(view) => view,
        Err(error) => {
            eprintln!("cozzle: browser: could not make the page of a new window: {error}");
            return None;
        }
    };
    let webview = view.webview();
    keep_visible_when_covered(&webview);
    let registered = watch_page(&webview, &links);
    let object: &objc2::runtime::AnyObject = &webview;
    let object = object.retain();
    let page = MadePage { view: MadeView::System(view), links, registered, size };
    let popup = NewWindow {
        url,
        size,
        by_user: asked.by_user,
        by_agent: opener.agent_opens_windows(),
        page: Cell::new(Some(dispatch2::MainThreadBound::new(page, mtm))),
    };
    // The opener's tab is gone when this fails, and the page goes with it.
    notices.try_send(Notice::Popup(popup)).ok()?;
    Some(object)
}

/// Makes the page of a new window, or refuses it with None. Runs inside the page's `window.open`. The app may be in
/// use further up the stack: then the window opens as a tab of its own, without the link.
#[cfg(target_os = "linux")]
fn open_window(
    opener: &Rc<Page>,
    asked: crate::browser_popup::NewPage,
    maker: &PageMaker,
    external_links: bool,
    notices: &smol::channel::Sender<Notice>,
) -> Option<webkit2gtk::WebView> {
    use wry::WebViewExtUnix as _;
    let crate::browser_popup::NewPage { opener: webview, url, by_script, by_user } = asked;
    let by_agent = opener.agent_opens_windows();
    // What a script opens counts as a pop-up until the engine tells more, below.
    if !admit_window(opener, &url, &Frame::default(), by_script, by_user, external_links, notices) {
        return None;
    }
    let links = Links::new(external_links, opener.open(is_counted(by_script, by_user), false));
    let Some(mut page) = maker.make(webview, links) else {
        if let Some(notice) = new_window(url, external_links, by_agent) {
            notices.try_send(notice).ok();
        }
        return None;
    };
    let webview = page.view.raw().webview();
    let (made, opener, notices) = (webview.clone(), opener.clone(), notices.clone());
    crate::browser_popup::when_told(&webview, move |told| {
        let is_web = url.starts_with("https://") || url.starts_with("http://");
        if is_web && external_links && told.size.is_none() {
            crate::browser_popup::close_page(&made);
            notices.try_send(Notice::External(url)).ok();
            return;
        }
        page.size = told.size.map(popup_size);
        page.links.page.set_counted(is_counted(page.size.is_some(), by_user));
        if told.keeps_opener {
            page.links.page.link_to(&opener);
        }
        // The opener's tab is gone when this fails, and the page goes with it.
        let popup = NewWindow { url, size: page.size, by_user, by_agent, page: Cell::new(Some(page)) };
        notices.try_send(Notice::Popup(popup)).ok();
    });
    Some(webview)
}

/// What it takes to make the page of a new window outside of the app's own turn.
#[cfg(target_os = "linux")]
#[derive(Clone)]
struct PageMaker {
    window: AnyWindowHandle,
    app: AsyncApp,
    session: Option<String>,
    /// Through which the page that opens the window gets its messages.
    channel: Option<Rc<world::Channel>>,
}

#[cfg(target_os = "linux")]
impl PageMaker {
    /// The page of a window that `opener` opens. None when it cannot be made now.
    fn make(&self, opener: webkit2gtk::WebView, links: Links) -> Option<LinkedPage> {
        use webkit2gtk::glib::object::ObjectExt as _;
        use wry::{WebViewBuilderExtUnix as _, WebViewExtUnix as _};
        if CONTEXTS.with(|contexts| contexts.try_borrow_mut().is_err()) {
            return None;
        }
        let session = self.session.as_deref();
        let built = self.app.clone().update_window(self.window, |_, window, cx| {
            build_view(
                |builder| {
                    let builder = crate::extensions::with_extensions(builder, session);
                    links.attach_to(builder).with_related_view(opener)
                },
                session,
                window,
                cx,
            )
        });
        // The outer error says that gpui is in use.
        let view = match built.ok()? {
            Ok(view) => view,
            Err(error) => {
                eprintln!("cozzle: browser: could not make the page of a new window: {error}");
                return None;
            }
        };
        // The web view library holds scripts back until a page loads, and a blank window never loads one. Only the
        // library listens so far.
        view.raw().webview().emit_by_name::<()>("load-changed", &[&webkit2gtk::LoadEvent::Committed]);
        let watched = watch_page(&view, &links, self.clone());
        Some(LinkedPage { view, links, watched, size: None, session: self.session.clone() })
    }
}

/// Passes a window that a page asks for to the app, or refuses it. Runs inside the event, see `browser_popup_win`.
#[cfg(target_os = "windows")]
fn open_window(
    opener: &Rc<Page>,
    asked: crate::browser_popup::NewPage,
    external_links: bool,
    session: Option<String>,
    notices: &smol::channel::Sender<Notice>,
) {
    let crate::browser_popup::NewPage { url, is_popup, size, by_user, request } = asked;
    // A form that cozzle submits for an agent is no click to the engine.
    let by_agent = opener.agent_opens_windows();
    let by_user = by_user || by_agent;
    // The navigation that follows does not know the frame that asked either, so it would not get further.
    let frame = Frame::default();
    if !admit_window(opener, &url, &frame, is_popup, by_user, external_links, notices) {
        return;
    }
    // Every window counts as linked. WebView2 does not say in time and for sure which ones dropped their opener.
    let links = Links::new(external_links, opener.open(is_counted(is_popup, by_user), true));
    let size = is_popup.then(|| popup_size(size));
    let page = LinkedPage { request, links, opener: opener.clone(), asked: Instant::now(), session, size };
    // When the opener's tab is gone, the page goes with the notice.
    notices.try_send(Notice::Popup(NewWindow { url, size, by_user, by_agent, page: Cell::new(Some(page)) })).ok();
}

/// gpui's view, as the parent wry puts a web view in.
#[cfg(target_os = "macos")]
struct AppView(objc2::rc::Retained<objc2_app_kit::NSView>);

#[cfg(target_os = "macos")]
impl wry::raw_window_handle::HasWindowHandle for AppView {
    fn window_handle(
        &self,
    ) -> Result<wry::raw_window_handle::WindowHandle<'_>, wry::raw_window_handle::HandleError> {
        use wry::raw_window_handle::{AppKitWindowHandle, WindowHandle};
        let view = std::ptr::NonNull::from(&*self.0).cast();
        // SAFETY: the view is retained by self, which the handle borrows.
        Ok(unsafe { WindowHandle::borrow_raw(AppKitWindowHandle::new(view).into()) })
    }
}

/// Smallest and default size of a pop-up's page, and the room its opener keeps around it.
const POPUP_MIN: (f32, f32) = (320., 240.);
const POPUP_DEFAULT: (f32, f32) = (500., 600.);
const POPUP_MARGIN: f32 = 24.;

/// The page size of a pop-up that asked for `asked`.
fn popup_size(asked: (Option<f32>, Option<f32>)) -> (f32, f32) {
    let side = |asked: Option<f32>, least: f32, usual: f32| {
        asked.filter(|side| side.is_finite() && *side > 0.).map_or(usual, |side| side.max(least))
    };
    (
        side(asked.0, POPUP_MIN.0, POPUP_DEFAULT.0),
        side(asked.1, POPUP_MIN.1, POPUP_DEFAULT.1),
    )
}

/// The size of the whole panel of a pop-up over a page area of `area`.
fn panel_size(page: (f32, f32), area: (f32, f32)) -> (f32, f32) {
    let room = |side: f32| (side - POPUP_MARGIN).max(0.);
    (page.0.min(room(area.0)), (page.1 + BAR_HEIGHT).min(room(area.1)))
}

impl Browser {
    /// Opens with a blank page, in the default store or the named `session`'s own store. Returns
    /// the reason when the system cannot make the web view.
    pub fn open(
        settings: &BrowserSettings,
        session: Option<&str>,
        window: &mut Window,
        cx: &mut App,
    ) -> wry::Result<Entity<Self>> {
        // A real web view needs the main thread and a desktop session, and crashes a test run.
        if cfg!(test) {
            return Err(std::io::Error::other("no web view in tests").into());
        }
        #[cfg(chromium)]
        if crate::cef_runtime::is_usable() {
            return Self::open_chromium(settings, session, window, cx);
        }
        let links = Links::new(settings.external_links, Page::new());
        let view = build_view(
            |builder| {
                links.attach_to(crate::extensions::with_extensions(builder, session).with_url("about:blank"))
            },
            session,
            window,
            cx,
        )?;
        #[cfg(target_os = "macos")]
        {
            use wry::WebViewExtMacOS as _;
            let registered = watch_page(&view.raw().webview(), &links);
            let browser = Self::show_new(view, links, None, settings, window, cx);
            browser.update(cx, |b, _| b.registered = Some(registered));
            Ok(browser)
        }
        #[cfg(target_os = "windows")]
        {
            let (_, watched) = watch_page(&view, session, &links);
            let browser = Self::with_view(view, links, settings, window, cx);
            browser.update(cx, |b, _| b.watch_with(watched, session.map(str::to_owned)));
            Ok(browser)
        }
        #[cfg(target_os = "linux")]
        {
            let session = session.map(str::to_owned);
            let maker =
                PageMaker { window: window.window_handle(), app: cx.to_async(), session: session.clone(), channel: None };
            let watched = watch_page(&view, &links, maker);
            Self::adopt(LinkedPage { view, links, watched, size: None, session }, settings, window, cx)
        }
    }

    /// Gives a page that another one opened its tab.
    #[cfg(target_os = "macos")]
    pub fn adopt(
        page: LinkedPage,
        settings: &BrowserSettings,
        window: &mut Window,
        cx: &mut App,
    ) -> wry::Result<Entity<Self>> {
        let mtm = objc2::MainThreadMarker::new().ok_or(wry::Error::NotMainThread)?;
        let MadePage { view, links, registered, size } = page.into_inner(mtm);
        let browser = match view {
            MadeView::System(view) => {
                let view = keep_focus(None, || WebView::new(view, window, cx));
                Self::show_new(view, links, size, settings, window, cx)
            }
            #[cfg(chromium)]
            MadeView::Chromium(page) => {
                if let Err(error) = keep_focus(None, || page.move_to(size.is_some(), window, cx)) {
                    page.close();
                    return Err(wry::Error::Io(std::io::Error::other(error)));
                }
                Self::show_chromium(page, links, size, settings, window, cx)
            }
        };
        browser.update(cx, |b, _| {
            b.registered = Some(registered);
            if size.is_some() {
                b.device = Device::Fit;
            }
        });
        Ok(browser)
    }

    /// Gives a page its tab.
    #[cfg(target_os = "linux")]
    pub fn adopt(
        page: LinkedPage,
        settings: &BrowserSettings,
        window: &mut Window,
        cx: &mut App,
    ) -> wry::Result<Entity<Self>> {
        let LinkedPage { view, links, watched, size, session } = page;
        let browser = Self::with_view(view, links, settings, window, cx);
        browser.update(cx, |b, _| {
            b.loads = watched.loads;
            b.registered = Some(watched.registered);
            b.session = session;
            b.popup_size = size;
            if size.is_some() {
                b.device = Device::Fit;
            }
        });
        Ok(browser)
    }

    /// Makes the page of a window that another page asked for, and its tab. That page goes on once it has the window.
    #[cfg(target_os = "windows")]
    pub fn adopt(
        page: LinkedPage,
        settings: &BrowserSettings,
        window: &mut Window,
        cx: &mut App,
    ) -> wry::Result<Entity<Self>> {
        use wry::{WebViewBuilderExtWindows as _, WebViewExtWindows as _};
        let LinkedPage { request, links, opener, asked, session, size } = page;
        // It is linked since its opener asked. When this fails, it never shows a document that others could reach.
        let ended = links.page.clone();
        let view = build_view(
            |builder| {
                let builder = crate::extensions::with_extensions(builder, session.as_deref());
                links.attach_to(builder).with_environment(request.environment.clone())
            },
            session.as_deref(),
            window,
            cx,
        )
        .inspect_err(|_| ended.end())?;
        let (worlds, watched) = watch_page(&view, session.as_deref(), &links);
        let webview = view.raw().webview();
        worlds.move_to_window(&webview, || request.hand_over(&webview)).inspect_err(|_| ended.end())?;
        opener.waited_for_window(asked);
        let browser = Self::show_new(view, links, size, settings, window, cx);
        browser.update(cx, |b, _| {
            b.watch_with(watched, session);
            if size.is_some() {
                b.device = Device::Fit;
            }
        });
        Ok(browser)
    }

    #[cfg(target_os = "windows")]
    fn watch_with(&mut self, watched: Watched, session: Option<String>) {
        let Watched { contexts, loads, registered, keyboard } = watched;
        self.contexts = contexts;
        self.loads = loads;
        self.registered = Some(registered);
        self.keyboard = keyboard;
        self.session = session;
    }

    /// `with_view` for a page that nothing has drawn yet. It starts at 0×0 and gets its real place when first
    /// drawn. A tab opened in the background may never be drawn, so it gets a page size outside the window now.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn show_new(
        view: WebView,
        links: Links,
        size: Option<(f32, f32)>,
        settings: &BrowserSettings,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let window_size = window.viewport_size();
        let (w, h) = park_size(
            size.map(|(w, h)| (f64::from(w), f64::from(h))),
            (0., 0.),
            (0., 0.),
            Some((f64::from(window_size.width), f64::from(window_size.height))),
        );
        view.set_bounds(parked_bounds(w, h)).ok();
        let browser = Self::with_view(view, links, settings, window, cx);
        browser.update(cx, |b, _| b.popup_size = size);
        browser
    }

    fn with_view(
        view: WebView,
        links: Links,
        settings: &BrowserSettings,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        #[cfg(not(script_world))]
        let marks = links.marks.clone();
        let Links { notices, inbox, external_links, file_root, page, .. } = links;
        let view = cx.new(|_| view);
        #[cfg(target_os = "macos")]
        cx.observe_release(&view, |_, cx| keep_keyboard_of_others(cx)).detach();
        let view = PageView::System(view);
        let browser = cx.new(|cx| Self::create(view, inbox, window, cx));
        #[cfg(page_dialogs)]
        crate::js_dialogs::watch(browser.read(cx).webview_ptr(cx), move || {
            notices.try_send(Notice::Dialog).ok();
        });
        browser.update(cx, |b, cx| {
            b.configure(settings, external_links, file_root);
            b.page = page;
            #[cfg(not(script_world))]
            {
                b.marks = marks;
            }
            cx.notify();
        });
        browser
    }

    /// `open` with the Chromium engine.
    #[cfg(chromium)]
    fn open_chromium(
        settings: &BrowserSettings,
        session: Option<&str>,
        window: &mut Window,
        cx: &mut App,
    ) -> wry::Result<Entity<Self>> {
        let links = Links::new(settings.external_links, Page::new());
        let size = window.viewport_size();
        let size = park_size(None, (f64::from(size.width), f64::from(size.height)), (0., 0.), None);
        let page = keep_focus(None, || browser_cef::CefPage::open(&links, size, session, window, cx))
            .map_err(|e| wry::Error::Io(std::io::Error::other(e)))?;
        let registered = page.register();
        let browser = Self::show_chromium(page, links, None, settings, window, cx);
        browser.update(cx, |b, _| b.registered = Some(registered));
        Ok(browser)
    }

    #[cfg(chromium)]
    fn show_chromium(
        page: browser_cef::CefPage,
        links: Links,
        popup_size: Option<(f32, f32)>,
        settings: &BrowserSettings,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let Links { notices, inbox, external_links, file_root, page: linked, .. } = links;
        crate::js_dialogs::watch(page.key(), move || {
            notices.try_send(Notice::Dialog).ok();
        });
        // A new tab counts as shown until it is hidden (`set_shown`).
        page.unpark();
        let view = PageView::Chromium(page);
        let browser = cx.new(|cx| Self::create(view, inbox, window, cx));
        browser.update(cx, |b, cx| {
            b.configure(settings, external_links, file_root);
            b.page = linked;
            b.popup_size = popup_size;
            // After `create`'s own release steps, so an open dialog is answered first.
            cx.on_release(|this: &mut Self, _| {
                if let PageView::Chromium(page) = &this.view {
                    page.close();
                }
            })
            .detach();
            cx.notify();
        });
        browser
    }

    /// What a new tab takes from the settings, and what it shares with its page's callbacks.
    fn configure(
        &mut self,
        settings: &BrowserSettings,
        external_links: Arc<AtomicBool>,
        file_root: Arc<Mutex<Option<String>>>,
    ) {
        self.external_links = external_links;
        self.file_root = file_root;
        self.search = settings.search;
        self.device = Device::parse(&settings.device).unwrap_or(Device::Fit);
        self.base_zoom = settings.zoom;
    }

    /// 바뀐 설정을 이미 연 탭에 반영한다. 화면 크기와 시작 페이지는 새 탭부터다.
    pub fn apply_settings(&mut self, settings: &BrowserSettings, cx: &mut Context<Self>) {
        self.search = settings.search;
        self.base_zoom = settings.zoom;
        self.external_links
            .store(settings.external_links, Ordering::Relaxed);
        cx.notify();
    }

    /// 주소 칸에 키 입력을 주고 주소 전체를 고른다.
    /// 웹뷰가 운영체제 키보드 포커스를 쥐고 있으면 gpui 포커스만 옮겨서는 글자가 페이지로 가므로,
    /// 운영체제 포커스도 앱 화면으로 돌린다.
    /// 페이지를 눌러 고른 탭: 앱 포커스를 페이지에 둔다. 운영체제 키 입력 자리는 누른 웹뷰가 가져간다.
    pub fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
    }

    /// Takes the system keyboard focus from the page back to the app's view.
    fn focus_app(&self, cx: &App) {
        match &self.view {
            PageView::System(view) => view.read(cx).raw().focus_parent().ok(),
            #[cfg(chromium)]
            PageView::Chromium(page) => {
                page.focus_app();
                Some(())
            }
        };
    }

    pub fn focus_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A restored tab gets focus while its page still loads; show the address it is opening.
        self.sync_address(window, cx);
        self.focus_app(cx);
        self.address.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    #[cfg(chromium)]
    pub fn is_chromium(&self) -> bool {
        matches!(self.view, PageView::Chromium(_))
    }

    /// Clears all site data (cookies, localStorage, IndexedDB, cache) of this tab's store, which every tab of
    /// the same session shares, then calls `done`. macOS clears a store without its tab
    /// (`browser_session::clear_all`).
    #[cfg(not(target_os = "macos"))]
    pub fn clear_site_data(&self, cx: &App, done: impl FnOnce(Result<(), String>) + Send + 'static) {
        let PageView::System(view) = &self.view;
        crate::session_cookies::clear(view.read(cx).raw(), done);
    }

    fn create(
        view: PageView,
        inbox: smol::channel::Receiver<Notice>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let address =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("browser.address_placeholder")));
        let address_sub = cx.subscribe_in(
            &address,
            window,
            |this: &mut Self, input, event, window, cx| {
                if let InputEvent::Change = event {
                    // `set_value` sends no Change, so this is the user's typing.
                    this.address_edited = true;
                    this.touched = true;
                }
                if let InputEvent::PressEnter { .. } = event {
                    this.address_edited = false;
                    let text = input.read(cx).value().to_string();
                    this.navigate(&text, cx);
                    cx.notify();
                    // 주소를 연 뒤에는 입력 칸에서 빠져나와 페이지를 본다.
                    this.focus.focus(window, cx);
                }
            },
        );
        // 탭을 닫을 때 떠 있던 대화상자는 기본값으로 넘긴다. 페이지가 답을 기다리며 멈춰 있지 않게.
        #[cfg(page_dialogs)]
        cx.on_release(|this: &mut Self, cx| crate::js_dialogs::forget(this.webview_ptr(cx)))
            .detach();
        #[cfg(target_os = "windows")]
        cx.on_release(|this: &mut Self, cx| {
            let PageView::System(view) = &this.view;
            crate::session_cookies::closing(this.session.as_deref(), view, cx);
        })
        .detach();
        let pump = cx.spawn_in(window, async move |this, cx| {
            while let Ok(notice) = inbox.recv().await {
                let applied = this.update_in(cx, |this, window, cx| {
                    match notice {
                        // Sign-ins usually end in a new page, so save session cookies then.
                        Notice::Committed => {
                            crate::browser_data::save_soon(cx);
                            this.page_tools.new_document();
                            // The page's own notice may have come before this one.
                            this.read_page_tools(cx);
                            this.page_moved(true, window, cx);
                        }
                        Notice::PageEnded => {
                            this.page_ended = true;
                            this.leave_question(true, cx);
                            this.page_tools.new_document();
                            if this.shown {
                                this.restore_lost_page(cx);
                            }
                            this.sync_address(window, cx);
                        }
                        Notice::SignIn(sign_in) => this.signed_in(sign_in, window, cx),
                        Notice::Moved => {
                            // 이동 요청 주소가 아니라 실제로 연 문서 주소를 쓴다. 요청은 iframe 이동이거나
                            // 취소·실패할 수 있어, 그 주소를 쓰면 문서는 그대로인데 주소만 바뀐다.
                            this.remember_url(cx);
                            let url = this.url(cx);
                            let moved = this.logins.first().is_some_and(|l| {
                                crate::logins::origin_of(&url).as_deref() != Some(&l.origin)
                            });
                            if moved {
                                this.logins.clear();
                                this.login_menu = false;
                            }
                            this.page_tools.keep_for(&url);
                            this.sync_address(window, cx);
                            this.page_moved(false, window, cx);
                            this.sync_drawings(false, cx);
                            // 같은 문서 안 이동(#)은 이동을 정한 뒤에 주소가 바뀌고 commit 소식이 없어 조금 뒤 한 번 더 맞춘다.
                            cx.spawn_in(window, async move |this, cx| {
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(300))
                                    .await;
                                this.update_in(cx, |this, window, cx| {
                                    this.remember_url(cx);
                                    this.sync_address(window, cx)
                                })
                                .ok();
                            })
                            .detach();
                        }
                        Notice::Title(title) => {
                            this.title = Some(title).filter(|t| !t.trim().is_empty());
                        }
                        Notice::Favicon(origin, png) => {
                            let image = Arc::new(Image::from_bytes(ImageFormat::Png, png));
                            this.favicon = Some((origin, image));
                        }
                        Notice::Key(key) => cx.emit(key),
                        Notice::UserScripts(url) => {
                            // A new document starts with Design Mode off in its script.
                            if this.design {
                                this.set_design(true, cx);
                            }
                            let now = this.url(cx);
                            // Sent once per document at DOMContentLoaded; frames send their own address.
                            if same_page(&url, &now) {
                                this.sync_drawings(true, cx);
                            }
                            if let Some(guard) = user_script_guard(&url, &now)
                                && let Some(js) = crate::extensions::user_script_code(&now)
                            {
                                let guarded = format!("if ({guard}) {{\n{js}\n}}");
                                this.run_script(&guarded, cx);
                            }
                        }
                        Notice::External(url) => cx.open_url(&url),
                        Notice::Popup(popup) => cx.emit(PopupEvent::Opened(Box::new(popup))),
                        Notice::PopupRefused { is_reported } => {
                            this.popup_refused = Some(Instant::now());
                            if is_reported {
                                cx.emit(PopupEvent::Refused);
                            }
                        }
                        Notice::Closed => cx.emit(PopupEvent::Closed),
                        Notice::LoginForm(origin, present) => {
                            this.login_form = present.then(|| this.url(cx));
                            this.logins = if present {
                                crate::logins::for_origin(&origin)
                            } else {
                                Vec::new()
                            };
                            this.login_menu = false;
                        }
                        Notice::Passkey(block) => this.passkey_notice = Some(block),
                        Notice::ToolsChanged => this.read_page_tools(cx),
                        #[cfg(page_dialogs)]
                        Notice::Dialog => this.sync_dialog(window, cx),
                        #[cfg(not(page_dialogs))]
                        Notice::Dialog => {}
                        #[cfg(script_world)]
                        Notice::Design(pick) => {
                            this.touched = true;
                            this.design_picked(pick, window, cx);
                        }
                        #[cfg(not(script_world))]
                        Notice::Design(_) => {}
                        Notice::Typed => this.touched = true,
                        Notice::PageFocused => {
                            this.touched = true;
                            this.device_menu = false;
                            this.close_page_tools();
                            this.focus.focus(window, cx);
                        }
                        #[cfg(target_os = "windows")]
                        Notice::KeyboardLost => this.keep_keyboard(window, cx),
                        Notice::Cursor(cursor) => this.cursor = cursor,
                    }
                    cx.notify();
                });
                if applied.is_err() {
                    break;
                }
            }
        });

        // 만들 때 포커스를 가져가지 않는다. 뒤에서 여는 탭이 사용자가 치던 곳을 빼앗지 않게,
        // 보는 탭이 될 때 부르는 쪽(focus_active)이 옮긴다.
        Self {
            view,
            address,
            focus: cx.focus_handle(),
            title: None,
            favicon: None,
            last_url: String::new(),
            drawings: Vec::new(),
            drawn_at: String::new(),
            page_ended: false,
            lost_reloads: Vec::new(),
            loading_redraw: false,
            shown: true,
            device: Device::Fit,
            device_menu: false,
            cursor: CursorStyle::Arrow,
            area: Rc::new(Cell::new((0., 0.))),
            zoom: 1.,
            base_zoom: 1.,
            search: SearchEngine::Google,
            external_links: Arc::new(AtomicBool::new(false)),
            file_root: Arc::default(),
            select_address_on_up: false,
            address_edited: false,
            touched: false,
            login_form: None,
            hints: None,
            logins: Vec::new(),
            login_menu: false,
            passkey_notice: None,
            page_tools: page_tools::PageTools::new(cx.focus_handle()),
            page_marks: page_marks::PageMarks::default(),
            login_asks: LoginAsks::default(),
            #[cfg(page_dialogs)]
            dialog_focus: cx.focus_handle(),
            #[cfg(page_dialogs)]
            dialog: None,
            design: false,
            design_card: None,
            #[cfg(not(script_world))]
            marks: Default::default(),
            page: Page::new(),
            registered: None,
            #[cfg(target_os = "windows")]
            keyboard: Rc::default(),
            #[cfg(target_os = "windows")]
            took_keyboard: Cell::new(None),
            #[cfg(target_os = "windows")]
            contexts: crate::browser_devtools::Contexts::shared(),
            popup_size: None,
            panel: None,
            is_panel: false,
            popup_refused: None,
            #[cfg(not(target_os = "macos"))]
            loads: Default::default(),
            #[cfg(not(target_os = "macos"))]
            session: None,
            sign_in: SignInMemory::default(),
            agent_acted: Cell::new(None),
            fills: 0,
            _pump: pump,
            _address: address_sub,
        }
    }

    /// Shows the document address in the address field, unless the user is typing there.
    /// Focus alone is not typing: a shown tab focuses its field (`focus_address`), and a restored
    /// tab got focus before its page committed, so its field stayed empty.
    fn sync_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.url(cx);
        let focused = self.address.read(cx).focus_handle(cx).is_focused(window);
        let shown_already = self.address.read(cx).value() == url;
        if shown_already || !shows_page_address(focused, self.address_edited) {
            return;
        }
        self.address_edited = false;
        self.address.update(cx, |input, cx| {
            input.set_value(url, window, cx);
            // Keep what `focus_address` gave: typing replaces the whole address.
            if focused {
                input.select_all(window, cx);
            }
        });
    }

    /// Keeps the address the web view reports now, if it reports one.
    fn remember_url(&mut self, cx: &App) {
        let url = self.page_url(cx);
        if !is_blank(&url) {
            self.last_url = url;
        }
    }

    /// Opens the last address again when the page process ended or the web view lost its page,
    /// unless that happened too often lately: a page that keeps ending its process would loop.
    fn restore_lost_page(&mut self, cx: &mut Context<Self>) {
        let ended = std::mem::take(&mut self.page_ended);
        if !self.lost_page(ended, self.loading(cx), cx) {
            return;
        }
        if !may_reload_lost_page(&mut self.lost_reloads, std::time::Instant::now()) {
            eprintln!("cozzle: a tab's page process keeps ending; it waits for a manual reload");
            return;
        }
        let url = self.last_url.clone();
        self.navigate(&url, cx);
    }

    /// Whether the tab should open `last_url` again. A linked page can be blanked by another one, which is no loss.
    fn lost_page(&self, ended: bool, loading: bool, cx: &App) -> bool {
        let is_blank_on_purpose = self.page.is_linked() && !ended;
        !is_blank_on_purpose && should_restore(ended, &self.page_url(cx), loading, &self.last_url)
    }

    /// The web view sends no notice when a load ends, so redraw until it has.
    fn redraw_while_loading(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.loading_redraw, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LOADING_REDRAW).await;
            this.update(cx, |this, cx| {
                this.loading_redraw = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn reload(&self, cx: &App) -> Navigation {
        // After its page process ended the tab holds about:blank, and reloading that shows nothing.
        if self.lost_page(false, false, cx) {
            return self.load(&self.last_url, cx);
        }
        #[cfg(target_os = "macos")]
        return match &self.view {
            PageView::System(view) => crate::browser_nav::reload(&webview(view, cx)),
            #[cfg(chromium)]
            PageView::Chromium(page) => page.reload(),
        };
        #[cfg(not(target_os = "macos"))]
        {
            let request = self.loads.borrow_mut().request_reload(Instant::now());
            match &self.view {
                PageView::System(view) => view.read(cx).raw().reload().ok(),
            };
            Navigation {
                started: true,
                expect: None,
                request,
            }
        }
    }

    /// Runs JavaScript in the page without waiting for a result.
    fn run_script(&self, js: &str, cx: &App) {
        #[cfg(target_os = "windows")]
        drop(self.eval(js, cx));
        #[cfg(not(target_os = "windows"))]
        match &self.view {
            PageView::System(view) => view.read(cx).raw().evaluate_script(js).ok(),
            #[cfg(chromium)]
            PageView::Chromium(page) => {
                page.run(js);
                Some(())
            }
        };
    }

    /// `eval` that says whether the script counts as a click of the user. Not `ExecuteScript`, which the wry library
    /// calls: to WebView2 every script does then, and the page may open windows over what the user looks at.
    #[cfg(target_os = "windows")]
    fn eval_as(&self, js: &str, as_user: bool, cx: &App) -> smol::channel::Receiver<String> {
        use wry::WebViewExtWindows as _;
        let PageView::System(view) = &self.view;
        crate::browser_devtools::eval_in_page(&view.read(cx).raw().webview(), js, as_user)
    }

    /// Runs an agent's action in the page, like `eval`. Its time starts here (`expect_agent_window`), together with the
    /// click that WebView2 takes it for, so a page cannot use that click once the action no longer counts.
    pub fn act_in_page(&self, js: &str, cx: &App) -> smol::channel::Receiver<String> {
        self.expect_agent_window();
        #[cfg(target_os = "windows")]
        return self.eval_as(js, true, cx);
        #[cfg(not(target_os = "windows"))]
        self.eval(js, cx)
    }

    /// Runs JavaScript in the page and answers with its result as JSON text. Never a click of the user: what only reads
    /// the page may run many times after an agent's action (`act_in_page`).
    pub fn eval(&self, js: &str, cx: &App) -> smol::channel::Receiver<String> {
        #[cfg(target_os = "macos")]
        {
            let webview = match &self.view {
                PageView::System(view) => webview(view, cx),
                #[cfg(chromium)]
                PageView::Chromium(page) => return page.eval(js),
            };
            run_script_in(&webview, js)
        }
        #[cfg(target_os = "windows")]
        return self.eval_as(js, false, cx);
        #[cfg(target_os = "linux")]
        {
            let (sender, receiver) = smol::channel::bounded(1);
            let sent = match &self.view {
                PageView::System(view) => {
                    view.read(cx)
                        .raw()
                        .evaluate_script_with_callback(js, move |result| {
                            sender.try_send(result).ok();
                        })
                }
            };
            if let Err(error) = sent {
                let (sender, failed) = smol::channel::bounded(1);
                sender
                    .try_send(serde_json::json!({ "error": error.to_string() }).to_string())
                    .ok();
                return failed;
            }
            receiver
        }
    }

    /// 운영체제 웹뷰(WKWebView) 객체 주소. 대화상자 자동 답처럼 웹뷰마다 따로 두는 것의 열쇠다.
    #[cfg(target_os = "macos")]
    pub fn webview_ptr(&self, cx: &App) -> usize {
        match &self.view {
            PageView::System(view) => objc2::rc::Retained::as_ptr(&webview(view, cx)) as usize,
            #[cfg(chromium)]
            PageView::Chromium(page) => page.key(),
        }
    }

    /// The WebView2 object's address, the key of this tab's page dialogs (`install_windows_hooks`).
    #[cfg(target_os = "windows")]
    pub fn webview_ptr(&self, cx: &App) -> usize {
        use windows::core::Interface as _;
        use wry::WebViewExtWindows as _;
        match &self.view {
            PageView::System(view) => view.read(cx).raw().webview().as_raw() as usize,
        }
    }

    /// The WebKitGTK web view's address, the key of this tab's page dialogs (`js_dialogs::attach`).
    #[cfg(target_os = "linux")]
    pub fn webview_ptr(&self, cx: &App) -> usize {
        use webkit2gtk::glib::object::ObjectType as _;
        use wry::WebViewExtUnix as _;
        match &self.view {
            PageView::System(view) => view.read(cx).raw().webview().as_ptr() as usize,
        }
    }

    /// A PNG of `rect` (CSS pixels on the visible page, x, y, width, height), or of the visible page.
    #[cfg(target_os = "linux")]
    pub fn screenshot(
        &self,
        rect: Option<(f64, f64, f64, f64)>,
        done: impl FnOnce(Result<std::path::PathBuf, String>) + 'static,
        cx: &App,
    ) {
        use wry::WebViewExtUnix as _;
        let z = self.zoom;
        let rect = rect.map(|(x, y, w, h)| (x * z, y * z, w * z, h * z));
        let webview = match &self.view {
            PageView::System(view) => view.read(cx).raw().webview(),
        };
        crate::page_shot::take(&webview, rect, done);
    }

    /// The visible page as an image, a piece of a stitched whole-page capture.
    #[cfg(target_os = "linux")]
    pub fn capture(
        &self,
        done: impl FnOnce(Result<crate::page_shot::Image, String>) + 'static,
        cx: &App,
    ) {
        use wry::WebViewExtUnix as _;
        let webview = match &self.view {
            PageView::System(view) => view.read(cx).raw().webview(),
        };
        crate::page_shot::capture(&webview, done);
    }

    /// A PNG of `rect` (CSS pixels on the visible page, x, y, width, height), or of the visible page.
    #[cfg(target_os = "windows")]
    pub fn screenshot(
        &self,
        rect: Option<(f64, f64, f64, f64)>,
        done: impl FnOnce(Result<std::path::PathBuf, String>) + 'static,
        cx: &App,
    ) {
        use wry::WebViewExtWindows as _;
        let webview = match &self.view {
            PageView::System(view) => view.read(cx).raw().webview(),
        };
        let shot = world::screenshot(&webview, rect);
        save_shot(shot, done, cx);
    }

    /// One PNG of the whole document (`size` in CSS pixels).
    #[cfg(target_os = "windows")]
    pub fn full_shot(
        &self,
        size: (f64, f64),
        done: impl FnOnce(Result<std::path::PathBuf, String>) + 'static,
        cx: &App,
    ) {
        use wry::WebViewExtWindows as _;
        let webview = match &self.view {
            PageView::System(view) => view.read(cx).raw().webview(),
        };
        let shot = world::full_page(&webview, size);
        save_shot(shot, done, cx);
    }

    /// 화면을 PNG로 찍는다. `rect`는 웹뷰 화면 기준 CSS 픽셀(x, y, 너비, 높이)이고 None이면 보이는 화면 전체.
    #[cfg(target_os = "macos")]
    pub fn screenshot(
        &self,
        rect: Option<(f64, f64, f64, f64)>,
        done: impl FnOnce(Result<std::path::PathBuf, String>) + 'static,
        cx: &App,
    ) {
        use objc2_foundation::{NSPoint, NSRect, NSSize};
        let webview = match &self.view {
            PageView::System(view) => webview(view, cx),
            #[cfg(chromium)]
            PageView::Chromium(page) => return save_shot(page.screenshot(rect), done, cx),
        };
        // CSS 픽셀에 페이지 배율을 곱하면 웹뷰 포인트다.
        let z = self.zoom;
        let rect = rect
            .map(|(x, y, w, h)| NSRect::new(NSPoint::new(x * z, y * z), NSSize::new(w * z, h * z)));
        crate::page_shot::take(&webview, rect, done);
    }

    /// 문서 전체(CSS 픽셀 너비·높이)를 한 장으로 찍는다(`page_shot::full_page`).
    #[cfg(target_os = "macos")]
    pub fn full_shot(
        &self,
        (w, h): (f64, f64),
        done: impl FnOnce(Result<std::path::PathBuf, String>) + 'static,
        cx: &App,
    ) {
        use objc2_foundation::{NSPoint, NSRect, NSSize};
        let webview = match &self.view {
            PageView::System(view) => webview(view, cx),
            #[cfg(chromium)]
            PageView::Chromium(page) => return save_shot(page.full_shot((w, h)), done, cx),
        };
        let z = self.zoom;
        let rect = NSRect::new(NSPoint::new(0., 0.), NSSize::new(w * z, h * z));
        crate::page_shot::full_page(&webview, rect, done);
    }

    /// 보이는 화면 전체를 그림(NSImage)으로 찍는다. PDF로 못 찍을 때 조각을 이어 쓴다.
    #[cfg(target_os = "macos")]
    pub fn capture(
        &self,
        done: impl FnOnce(Result<objc2::rc::Retained<objc2::runtime::AnyObject>, String>) + 'static,
        cx: &App,
    ) {
        let webview = match &self.view {
            PageView::System(view) => webview(view, cx),
            // Its `full_shot` takes the whole page at once, so nothing is stitched from pieces.
            #[cfg(chromium)]
            PageView::Chromium(_) => {
                return done(Err("Chromium could not capture the whole page".into()));
            }
        };
        crate::page_shot::capture(&webview, None, done);
    }

    /// CSS 픽셀 하나가 웹뷰 포인트 몇인지(화면 크기 맞춤·확대 비율).
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    /// 페이지가 열리는(이동 중인) 동안인지.
    pub fn loading(&self, cx: &App) -> bool {
        #[cfg(target_os = "macos")]
        {
            let webview = match &self.view {
                PageView::System(view) => webview(view, cx),
                #[cfg(chromium)]
                PageView::Chromium(page) => return page.loading(),
            };
            // SAFETY: WKWebView의 isLoading 속성이다.
            let loading: objc2::runtime::Bool = unsafe { objc2::msg_send![&*webview, isLoading] };
            loading.as_bool()
        }
        // WebKitGTK says so itself, from the request on.
        #[cfg(target_os = "linux")]
        {
            use webkit2gtk::WebViewExt as _;
            use wry::WebViewExtUnix as _;
            match &self.view {
                PageView::System(view) => view.read(cx).raw().webview().is_loading(),
            }
        }
        #[cfg(target_os = "windows")]
        {
            let _ = cx;
            self.loads.borrow().loading(Instant::now())
        }
    }

    /// 에이전트가 지금 문서에 `browser eval`을 돌린다고 적는다. 입력 칸을 엿보는 코드를 심어 둘 수 있어
    /// 그 문서에는 로그인 정보를 채우지 않는다. 표시는 떨어진 스크립트 세계의 전역이라 페이지가 지울 수 없고,
    /// 새 문서를 열면 저절로 사라진다. 페이지 세계의 패스키 문지기에도 같은 표시를 남긴다.
    pub fn mark_scripted(&self, cx: &App) {
        self.mark_agent(true, cx);
        #[cfg(script_world)]
        drop(self.eval_isolated("window.__cozzleScripted = true; 'ok'", cx));
        #[cfg(not(script_world))]
        self.marks.mark_scripted();
    }

    /// Asks to run an agent's script or page tool here. Refused when a login was filled where it could read it
    /// through a linked page; `filled_check` tells about this page's own document.
    pub fn start_script(&self) -> Result<linked_pages::Script, linked_pages::Refused> {
        self.page.start_script()
    }

    /// Runs an agent's script that `start_script` allowed.
    pub fn eval_agent(&self, js: &str, script: linked_pages::Script, cx: &App) -> smol::channel::Receiver<String> {
        let answer = self.act_in_page(js, cx);
        let (sender, receiver) = smol::channel::bounded(1);
        let too_long = cx.background_executor().timer(ANSWER_LIMIT);
        cx.spawn(async move |_| {
            if let Some(text) = script_answer(answer, script, too_long).await {
                sender.try_send(text).ok();
            }
        })
        .detach();
        receiver
    }

    /// The tab closes. Ends a linked page together with it (`browser_popup::Registered`).
    pub fn end_linked_page(&mut self, cx: &App) {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if self.page.is_linked() {
            crate::js_dialogs::forget(self.webview_ptr(cx));
            drop(self.registered.take());
        }
        #[cfg(target_os = "windows")]
        {
            use wry::WebViewExtWindows as _;
            let PageView::System(view) = &self.view;
            // A web view that goes while it shows hands the keyboard to the app, and by then another page may have it.
            view.read(cx).set_visible(false).ok();
            if self.page.is_linked() {
                crate::js_dialogs::forget(self.webview_ptr(cx));
                // The last page of a store still has to tell its session cookies. No page is left that could reach it.
                let is_last = crate::session_cookies::closing(self.session.as_deref(), view, cx);
                drop(self.registered.take());
                // SAFETY: WebView2 public API on the UI thread. The library closes it again when it drops the web view,
                // which does nothing then.
                if !is_last && unsafe { view.read(cx).raw().controller().Close() }.is_ok() {
                    self.page.end();
                }
            }
        }
    }

    /// Tells the page its tab id, which errors about linked pages name.
    pub fn set_tab(&self, tab: usize) {
        self.page.set_tab(tab);
    }

    /// 지금 문서에 로그인 정보를 채웠는지(답: JSON `true`/`false`). 채운 문서에서는 칸 값을 읽을 수 있는
    /// 명령을 막는다. 표시는 문서마다라 새 문서를 열면 풀린다(시간이 지나도 풀리지 않는다).
    /// `scripted`(곧 `browser eval`을 돌림)면 같은 스크립트 안에서 eval 표시를 먼저 적고 채움 여부를 읽는다.
    /// 둘로 나누면 확인과 표시 사이에 채우기가 끼어들어, 채운 문서에서 eval이 돌 수 있다.
    pub fn filled_check(&self, scripted: bool, cx: &App) -> smol::channel::Receiver<String> {
        if scripted {
            self.mark_agent(true, cx);
        }
        #[cfg(script_world)]
        return self.eval_isolated(filled_check_script(scripted), cx);
        #[cfg(not(script_world))]
        {
            let _ = cx;
            if scripted {
                self.marks.mark_scripted();
            }
            let (sender, receiver) = smol::channel::bounded(1);
            sender.try_send(self.marks.filled().to_string()).ok();
            receiver
        }
    }

    pub fn fills(&self) -> u64 {
        self.fills
    }

    /// 저장한 로그인 정보를 채운다. 채우기 직전에 탭 주소를 다시 확인하고, 페이지 스크립트와 떨어진
    /// 별도 스크립트 세계에서 맨 위 문서에만 넣는다. 답(JSON 글)에는 비밀값이 없다.
    /// `checked` is for this one fill. An extension or user script may have started since.
    pub fn fill_saved(
        &mut self,
        origin: &str,
        fill: &Fill,
        submit: bool,
        checked: crate::ext_consent::Checked,
        cx: &App,
    ) -> Result<smol::channel::Receiver<String>, String> {
        if !checked.is_current() {
            return Err(tr("logins.error.try_again").into());
        }
        self.fills += 1;
        // An agent's fill may have waited for the user or the store since its command began.
        self.note_agent_move();
        #[cfg(not(script_world))]
        {
            let url = self.url(cx);
            fill_target_ok(&url, self.loading(cx), origin)?;
            if self.marks.scripted() {
                return Err(tr("logins.error.scripted").into());
            }
            // The script runs in the page world here. The page can always read its own fields;
            // what matters is that agents cannot, which the marks enforce after the fill.
            let marks = self.marks.clone();
            let token = marks.fill_started();
            let (sender, receiver) = smol::channel::bounded(1);
            let view = match &self.view {
                PageView::System(view) => view.read(cx),
            };
            view.raw()
                .evaluate_script_with_callback(&fill_script(origin, fill, submit), move |answer| {
                    // wry hands back the JSON of the returned string.
                    let text = serde_json::from_str::<String>(&answer).unwrap_or(answer);
                    marks.fill_answered(token, &text);
                    sender.try_send(text).ok();
                })
                .map_err(|e| e.to_string())?;
            Ok(receiver)
        }
        #[cfg(script_world)]
        {
            let url = self.url(cx);
            fill_target_ok(&url, self.loading(cx), origin)?;
            // The script itself refuses a document an agent ran a script in. This is about the linked pages.
            let started = self.page.start_fill().map_err(|refused| match refused {
                Refused::Busy => tr("logins.error.busy").to_owned(),
                Refused::Linked(tabs) => crate::i18n::tr_args("logins.error.linked_scripted", &[("tabs", &tabs)]),
                Refused::Alone => tr("logins.error.scripted").to_owned(),
            })?;
            let answer = self.eval_isolated(&fill_script(origin, fill, submit), cx);
            let (sender, receiver) = smol::channel::bounded(1);
            let too_long = cx.background_executor().timer(ANSWER_LIMIT);
            cx.spawn(async move |_| {
                if let Some(text) = fill_answer(answer, started, too_long).await {
                    sender.try_send(text).ok();
                }
            })
            .detach();
            Ok(receiver)
        }
    }

    /// 지금 문서에 비밀번호 칸·2단계 인증 코드 칸이 보이는지 본다(답: `{ok,password,otp}`). 칸 값은 읽지 않는다.
    /// 여러 단계 로그인이 다음 화면을 기다릴 때 쓴다.
    pub fn probe_login(&self, origin: &str, cx: &App) -> smol::channel::Receiver<String> {
        #[cfg(script_world)]
        {
            let args = serde_json::json!({ "origin": origin, "mode": "probe" });
            let js = include_str!("login_fill.js").replace("__ARGS__", &args.to_string());
            self.eval_isolated(&js, cx)
        }
        #[cfg(not(script_world))]
        {
            let args = serde_json::json!({ "origin": origin, "mode": "probe" });
            let js = include_str!("login_fill.js").replace("__ARGS__", &args.to_string());
            let (sender, receiver) = smol::channel::bounded(1);
            let view = match &self.view {
                PageView::System(view) => view.read(cx),
            };
            let sent = view.raw().evaluate_script_with_callback(&js, move |answer| {
                let text = serde_json::from_str::<String>(&answer).unwrap_or(answer);
                sender.try_send(text).ok();
            });
            if sent.is_err() {
                let (sender, failed) = smol::channel::bounded(1);
                sender.try_send(r#"{"ok":false}"#.into()).ok();
                return failed;
            }
            receiver
        }
    }

    /// 페이지 스크립트와 떨어진 스크립트 세계(WKContentWorld)의 맨 위 문서에서 돌린다.
    /// 그 세계의 전역·함수는 페이지나 `browser eval`이 보거나 바꿀 수 없다. 스크립트는 글을 돌려줘야 한다.
    #[cfg(script_world)]
    fn eval_isolated(&self, js: &str, cx: &App) -> smol::channel::Receiver<String> {
        self.eval_in_world(js, world::LOGIN_WORLD, cx)
    }

    /// Runs `js` in the top-level document of the named script world.
    #[cfg(target_os = "linux")]
    fn eval_in_world(
        &self,
        js: &str,
        name: &'static str,
        cx: &App,
    ) -> smol::channel::Receiver<String> {
        use wry::WebViewExtUnix as _;
        let webview = match &self.view {
            PageView::System(view) => view.read(cx).raw().webview(),
        };
        world::eval_in_world(&webview, js, name)
    }

    /// Runs `js` in the top-level document of the named script world.
    #[cfg(target_os = "windows")]
    fn eval_in_world(
        &self,
        js: &str,
        name: &'static str,
        cx: &App,
    ) -> smol::channel::Receiver<String> {
        use wry::WebViewExtWindows as _;
        let webview = match &self.view {
            PageView::System(view) => view.read(cx).raw().webview(),
        };
        world::eval_in_world(&webview, &self.contexts, js, name)
    }

    /// Runs `js` in the top-level document of the named script world.
    #[cfg(target_os = "macos")]
    fn eval_in_world(
        &self,
        js: &str,
        name: &'static str,
        cx: &App,
    ) -> smol::channel::Receiver<String> {
        let webview = match &self.view {
            PageView::System(view) => webview(view, cx),
            #[cfg(chromium)]
            PageView::Chromium(page) => return page.eval_in_world(js, name),
        };
        run_in_world(&webview, js, name)
    }

    /// 사용자가 열쇠 단추로 고른 로그인을 이 페이지 폼에 채운다(제출은 사용자가 한다).
    fn fill_login(&mut self, login: &crate::logins::Login, cx: &mut Context<Self>) {
        self.login_menu = false;
        let secret = crate::logins::secret_for_page(&login.origin, &login.username);
        let login = login.clone();
        cx.spawn(async move |this, cx| {
            let read = match secret.await {
                Ok((secret, basis)) => {
                    cx.background_spawn(async move { basis.check().map(|checked| (secret, checked)) }).await
                }
                Err(error) => Err(error),
            };
            this.update(cx, |this, cx| this.fill_read(&login, read, cx)).ok();
        })
        .detach();
        cx.notify();
    }

    /// The second half of `fill_login`. The store may have kept the user waiting, so `fill_saved` checks the
    /// page as it is now.
    fn fill_read(
        &mut self,
        login: &crate::logins::Login,
        secret: Result<(crate::logins::Secret, crate::ext_consent::Checked), String>,
        cx: &mut Context<Self>,
    ) {
        let answer = secret.and_then(|(secret, checked)| {
            let fill = Fill::Login {
                username: &login.username,
                password: &secret.password,
            };
            self.fill_saved(&login.origin, &fill, false, checked, cx)
        });
        if answer.is_ok() {
            crate::audit::event(
                None,
                "login.fill",
                serde_json::json!({ "site": login.origin, "account": login.username }),
            );
        }
        let origin = login.origin.clone();
        // 채웠거나 못 채웠으면 앱 알림 목록에 남긴다(누가 언제 채웠는지 사용자가 볼 수 있게).
        match answer {
            Ok(answer) => cx
                .spawn(async move |this, cx| {
                    let value = answer
                        .recv()
                        .await
                        .ok()
                        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                        .unwrap_or_default();
                    let error = (value["ok"] != true).then(|| {
                        value["error"]
                            .as_str()
                            .unwrap_or(tr("browser.fill_failed"))
                            .to_owned()
                    });
                    this.update(cx, |_, cx| cx.emit(LoginFilled { origin, error }))
                        .ok();
                })
                .detach(),
            Err(error) => cx.emit(LoginFilled {
                origin,
                error: Some(error),
            }),
        }
        cx.notify();
    }

    /// 에이전트 명령이 이 탭을 다루기 직전에 부른다. 같은 웹뷰의 스크립트는 차례대로 돌아서
    /// 뒤따르는 에이전트 스크립트보다 먼저 페이지에 닿는다.
    pub fn mark_agent(&self, script: bool, cx: &App) {
        self.note_agent_move();
        self.run_script(&agent_mark_script(script), cx);
        // A submit on this document is no longer the user's alone: no save bar (login_capture.js).
        #[cfg(script_world)]
        drop(self.eval_isolated(AGENT_ACTED_SCRIPT, cx));
        self.page.mark_agent_in_linked(script);
    }

    /// An agent is about to act in the page, which can open a window.
    pub fn expect_agent_window(&self) {
        self.page.expect_agent_window();
    }

    /// Whether the page was refused a new window since `at`.
    pub fn popup_refused_since(&self, at: Instant) -> bool {
        self.popup_refused.is_some_and(|refused| refused >= at)
    }

    /// An agent is about to move the tab or answer its dialog. The next page is then no sign that the
    /// user's submit worked.
    pub fn note_agent_move(&self) {
        self.agent_acted.set(Some(Instant::now()));
    }

    fn agent_acted_since(&self, at: Instant) -> bool {
        self.agent_acted.get().is_some_and(|acted| acted >= at)
    }

    /// Takes in what the user did on a sign-in or sign-up form.
    fn signed_in(&mut self, sign_in: SignIn, window: &mut Window, cx: &mut Context<Self>) {
        match sign_in {
            SignIn::Submitted(mut sign_in) => {
                // The address the tab shows, which follows in-page moves; the frame's
                // request address may lag behind it and look like a move.
                sign_in.url = self.url(cx);
                self.sign_in.submit(sign_in, &crate::logins::load());
                self.forget_after(SUBMIT_FRESH, cx);
            }
            SignIn::Unclear => self.sign_in.cancel(),
            SignIn::Worked => {
                if let Some(sign_in) = self.sign_in.submitted.take() {
                    self.offer_to_save(sign_in, window, cx);
                }
            }
            SignIn::SentBack(username) => self.sign_in.sent_back(&username),
            SignIn::Username(typed) => {
                self.sign_in.typed = typed;
                self.forget_after(REMEMBERED, cx);
            }
        }
    }

    /// Drops what is too old once `time` has passed.
    fn forget_after(&self, time: std::time::Duration, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(time + std::time::Duration::from_secs(1)).await;
            this.update(cx, |this, cx| {
                this.sign_in.expire(std::time::Instant::now());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The page moved (`commit`: a new document). A fresh submit turns into the save bar; a bar the user
    /// went past closes.
    fn page_moved(&mut self, commit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.url(cx);
        if let Some(sign_in) = self.sign_in.moved(commit, &url, std::time::Instant::now()) {
            self.offer_to_save(sign_in, window, cx);
        }
        self.sign_in.leave_site(&url);
    }

    /// Shows the save bar for a submit that seems to have worked, unless there is nothing to save.
    fn offer_to_save(&mut self, mut sign_in: Submitted, window: &mut Window, cx: &mut Context<Self>) {
        if sign_in.at.elapsed() > SUBMIT_FRESH || !crate::policy::current().saved_logins() {
            return;
        }
        let url = self.url(cx);
        let agent = sign_in.agent || self.agent_acted_since(sign_in.at);
        let saved = crate::logins::load();
        let never = crate::logins::never_list();
        let Some(account) = self.sign_in.account_for(&sign_in, &saved) else {
            return;
        };
        // A locked vault names no saved account the user did not type.
        let is_unlocked = crate::logins::unlocked();
        let is_typed =
            account == sign_in.username || self.sign_in.typed.as_ref().is_some_and(|t| t.username == account);
        sign_in.username = if is_unlocked || is_typed { account } else { Default::default() };
        let offer = |same: Option<bool>| {
            crate::logins::offer(&sign_in.origin, &sign_in.username, agent, &saved, &never, |_| same)
        };
        // Only a saved login whose password may differ needs the store.
        if offer(Some(false)) != Some(crate::logins::Offer::Update) {
            if offer(None).is_some() {
                self.show_offer(sign_in, url, window, cx);
            }
            return;
        }
        if !is_unlocked {
            // The saved password cannot be compared. Asking after every sign-in would be noise.
            if sign_in.form.is_new {
                self.show_offer(sign_in, url, window, cx);
            }
            return;
        }
        let read = crate::logins::secret(&sign_in.origin, &sign_in.username);
        let at = sign_in.at;
        sign_in.url = url.clone();
        self.sign_in.checking = Some(sign_in);
        cx.spawn_in(window, async move |this, cx| {
            let saved = read.await;
            this.update_in(cx, |this, window, cx| {
                // Gone when the user, the site or the time called it off during the read.
                let Some(sign_in) = this.sign_in.checking.take_if(|s| s.at == at) else {
                    return;
                };
                let is_new = saved.is_ok_and(|saved| saved.password != *sign_in.password);
                // The page may have its own sign-in or bar by now, or an agent acted on it.
                let is_free = this.sign_in.offer.is_none()
                    && this.sign_in.submitted.is_none()
                    && !this.agent_acted_since(at);
                if is_new && is_free && still_offered(sign_in.at.elapsed(), &url, &this.url(cx)) {
                    this.show_offer(sign_in, url, window, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn show_offer(&mut self, sign_in: Submitted, url: String, window: &mut Window, cx: &mut Context<Self>) {
        let saved = crate::logins::usernames(&sign_in.origin, &crate::logins::load());
        let name = sign_in.username.to_string();
        // Never focused here: the user may be typing in the page.
        let field = cx.new(|cx| {
            let mut field = InputState::new(window, cx).placeholder(tr("logins.placeholder.username"));
            field.set_value(name, window, cx);
            field
        });
        let typing = cx.subscribe_in(&field, window, |this: &mut Self, field, event, window, cx| {
            if let Some(offer) = &mut this.sign_in.offer {
                offer.username = zeroize::Zeroizing::new(field.read(cx).value().trim().to_owned());
            }
            if let InputEvent::PressEnter { .. } = event {
                this.save_offered(cx);
                this.focus.focus(window, cx);
            }
            cx.notify();
        });
        self.sign_in.offer = Some(SaveOffer {
            origin: sign_in.origin,
            username: sign_in.username,
            field: Some((field, typing)),
            saved,
            password: sign_in.password,
            url,
            steps: 0,
            shown: std::time::Instant::now(),
            error: None,
        });
        self.forget_after(REMEMBERED, cx);
    }

    /// Save or Update on the save bar: through the same store as Settings (Keychain or vault).
    pub(crate) fn save_offered(&mut self, cx: &mut Context<Self>) {
        let Some(offer) = self.sign_in.answer() else {
            return;
        };
        // Both keep the bar: the user fills in the name, or unlocks the vault and saves again.
        let missing = if offer.username.is_empty() {
            Some("logins.error.need_username")
        } else {
            (!crate::logins::unlocked()).then_some("logins.vault.locked")
        };
        if let Some(missing) = missing {
            self.sign_in.offer = offer.answered(Err(tr(missing).to_owned()));
            cx.notify();
            return;
        }
        let updated = offer.kind() == crate::logins::Offer::Update;
        let mut secret = crate::logins::Secret::default();
        secret.password.push_str(&offer.password);
        let saving =
            crate::logins::save_offered(offer.origin.clone(), offer.username.to_string(), secret, updated);
        cx.spawn(async move |this, cx| {
            let result = saving.await;
            let (origin, username) = (offer.origin.clone(), offer.username.to_string());
            if result.is_ok() {
                crate::audit::event(
                    None,
                    "login.save",
                    serde_json::json!({ "site": origin, "account": username }),
                );
            }
            let error = result.as_ref().err().cloned();
            this.update(cx, |this, cx| {
                // Back where the bar was, unless a newer submit came in.
                let is_same_site = crate::logins::origin_of(&this.url(cx)) == crate::logins::origin_of(&offer.url);
                let SignInMemory { submitted, checking, offer: newer, .. } = &this.sign_in;
                if is_same_site && submitted.is_none() && checking.is_none() && newer.is_none() {
                    this.sign_in.offer = offer.answered(result);
                    // The store may have kept the user waiting past the time.
                    this.sign_in.expire(std::time::Instant::now());
                }
                cx.emit(LoginSaved { origin, username, updated, error });
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn choose_account(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(offer) = &mut self.sign_in.offer {
            offer.username = zeroize::Zeroizing::new(name.to_owned());
            if let Some((field, _)) = &offer.field {
                // `set_value` sends no Change.
                field.update(cx, |field, cx| field.set_value(name.to_owned(), window, cx));
            }
            cx.notify();
        }
    }

    /// "Save password for <host>?" with its buttons, under the address bar.
    fn render_save_offer(&self, cx: &mut Context<Self>) -> Option<Div> {
        use crate::logins::Offer;
        let offer = self.sign_in.offer.as_ref()?;
        let host = offer.origin.trim_start_matches("https://");
        let kind = offer.kind();
        let (message, primary) = match kind {
            // Nothing to name yet.
            _ if offer.username.is_empty() => (
                crate::i18n::tr_args("browser.save.ask", &[("host", &host)]),
                tr("common.save"),
            ),
            Offer::Save => (
                crate::i18n::tr_args("browser.save.ask", &[("host", &host)]),
                tr("common.save"),
            ),
            Offer::AddAccount => (
                crate::i18n::tr_args(
                    "browser.save.add",
                    &[("username", &offer.username.as_str()), ("host", &host)],
                ),
                tr("common.save"),
            ),
            Offer::Update => (
                crate::i18n::tr_args("browser.save.update", &[("username", &offer.username.as_str())]),
                tr("browser.save.update_button"),
            ),
        };
        let action = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .flex_shrink_0()
                .px(px(8.))
                .py(px(3.))
                .rounded(px(6.))
                .font_weight(FontWeight::MEDIUM)
                .hover(|s| s.opacity(0.9))
                .child(label)
        };
        Some(
            div()
                .h(px(32.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .border_b_1()
                .border_color(theme::border())
                .bg(theme::selection())
                .text_size(px(12.))
                .child(
                    svg()
                        .path("icons/key.svg")
                        .size(px(14.))
                        .flex_shrink_0()
                        .text_color(theme::text_secondary()),
                )
                .child(match &offer.error {
                    Some(error) => div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_color(theme::deleted())
                        .child(error.clone()),
                    None => div().flex_1().min_w(px(0.)).truncate().child(message),
                })
                // Several accounts and no name: the user picks one or types another.
                .when(offer.username.is_empty() && crate::logins::unlocked(), |d| {
                    d.children(offer.saved.iter().take(OFFER_CHOICES).enumerate().map(|(ix, name)| {
                        let name = name.clone();
                        div()
                            .id(("save-offer-account", ix))
                            .flex_shrink_0()
                            .max_w(px(140.))
                            .truncate()
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(6.))
                            .hover(|s| s.bg(theme::border()))
                            .child(name.clone())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.choose_account(&name, window, cx);
                            }))
                    }))
                })
                .children(offer.field.as_ref().map(|(field, _)| {
                    div().w(px(180.)).flex_shrink_0().child(Input::new(field))
                }))
                .child(
                    action("save-offer-save", primary)
                        .bg(theme::accent())
                        .text_color(theme::text())
                        .on_click(cx.listener(|this, _, _, cx| this.save_offered(cx))),
                )
                .child(action("save-offer-later", tr("browser.save.not_now")).on_click(
                    cx.listener(|this, _, _, cx| {
                        drop(this.sign_in.answer());
                        cx.notify();
                    }),
                ))
                .when(kind != Offer::Update, |d| {
                    d.child(action("save-offer-never", tr("browser.save.never")).on_click(
                        cx.listener(|this, _, _, cx| {
                            if let Some(offer) = this.sign_in.answer() {
                                let result = crate::logins::set_never(&offer.origin, true);
                                this.sign_in.offer = offer.answered(result);
                            }
                            cx.notify();
                        }),
                    ))
                }),
        )
    }

    /// 주소를 연다. 주소 칸은 미리 바꾸지 않는다. 이동이 취소·실패하면 문서는 그대로인데
    /// 주소만 바뀐 채 남기 때문이다. 실제로 문서가 바뀌면(commit) 주소 칸을 맞춘다.
    pub fn navigate(&mut self, url: &str, cx: &mut Context<Self>) -> Navigation {
        // A tab with no page yet (just restored, never shown, or its page ended) keeps the address
        // it is opening, so a save during the load does not lose it.
        if is_blank(&self.page_url(cx)) {
            let target = address_to_url(url, self.search);
            if is_reopenable(&target) {
                self.last_url = target;
            }
        }
        self.load(url, cx)
    }

    /// Drawings to save with the tab.
    pub fn drawings(&self) -> &[serde_json::Value] {
        &self.drawings
    }

    /// Takes the drawings saved for `url` (a restored tab); they are drawn when that page loads.
    pub fn restore_drawings(&mut self, url: &str, mut drawings: Vec<serde_json::Value>) {
        self.page_marks.number(&mut drawings);
        self.drawn_at = url.to_owned();
        self.drawings = drawings;
    }

    /// Notes a `browser draw` of agent `by` that the page took, with the page's answer (see `saved_drawing`).
    pub fn note_drawing(
        &mut self,
        spec: &serde_json::Value,
        answer: &serde_json::Value,
        by: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let url = self.url(cx);
        if !same_page(&url, &self.drawn_at) {
            self.drawings.clear();
            self.drawn_at = url;
        }
        let mut drawing = saved_drawing(spec, answer);
        drawing["by"] = by.into();
        self.drawings.push(drawing);
        self.follow_marks(cx);
        cx.notify();
    }

    /// After the page moved: a new document of the same page gets its drawings again, and another
    /// page drops them (and clears the layer when the move stayed in the document).
    fn sync_drawings(&mut self, new_document: bool, cx: &mut Context<Self>) {
        self.leave_question(new_document, cx);
        if self.drawings.is_empty() {
            return;
        }
        if same_page(&self.url(cx), &self.drawn_at) {
            if new_document {
                let specs = page_marks::for_page(&self.drawings);
                // A new document thinks it is shown; a hidden tab tells it first, so it paints nothing yet.
                let shown = drawings_shown_script(self.shown);
                drop(self.eval(&format!("{shown}; window.__cozzle && window.__cozzle.redraw({specs})"), cx));
                self.follow_marks(cx);
            }
            return;
        }
        self.drawings.clear();
        if !new_document {
            drop(self.eval("window.__cozzle && window.__cozzle.draw({shape:'clear'})", cx));
        }
    }

    fn load(&self, url: &str, cx: &App) -> Navigation {
        let url = address_to_url(url, self.search);
        // 로컬 파일은 사용자·에이전트가 연 것만, 그 폴더 안에서만 연다. 이동 허락은 웹뷰가 묻기 전에 둔다.
        self.allow_files(file_root(&url));
        // 운영체제가 못 받는 주소면 열지 않는다(웹뷰 라이브러리는 그런 주소에서 패닉한다).
        #[cfg(target_os = "macos")]
        {
            let root = self
                .file_root
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let nav = match &self.view {
                PageView::System(view) => {
                    crate::browser_nav::load(&webview(view, cx), &url, root.as_deref())
                }
                #[cfg(chromium)]
                PageView::Chromium(page) => crate::browser_nav::spelled(&url).map(|url| {
                    self.allow_files(file_root(&url));
                    page.load(&url)
                }),
            };
            // 운영체제가 고쳐 쓴 주소(공백 등)로 허락 범위를 다시 맞춘다.
            if let Some(expect) = nav.as_ref().and_then(|n| n.expect.as_deref()) {
                self.allow_files(file_root(expect));
            }
            nav.unwrap_or(Navigation {
                started: false,
                expect: None,
                handle: None,
            })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let request = self.loads.borrow_mut().request(Some(&url), Instant::now());
            self.load_when_ready(&url, cx);
            Navigation {
                started: true,
                expect: Some(url),
                request,
            }
        }
    }

    /// Loads `url` once the last run's session cookies are back in the store, and no extension that a past run
    /// left in the profile can run in the page.
    #[cfg(target_os = "windows")]
    fn load_when_ready(&self, url: &str, cx: &App) {
        use wry::WebViewExtWindows as _;
        if !self.loads.borrow_mut().hold(url) {
            return;
        }
        let PageView::System(view) = &self.view;
        let (webview, loads, session) = (view.read(cx).raw().webview(), self.loads.clone(), self.session.clone());
        let load = move || {
            // In a statement of its own: WebView2 may tell of the start at once, which borrows it too.
            let url = loads.borrow_mut().release(Instant::now());
            if let Some(url) = url {
                // SAFETY: WebView2 public API on the UI thread.
                let _ = unsafe { webview.Navigate(&windows::core::HSTRING::from(url)) };
            }
        };
        crate::extensions::when_clear(self.session.as_deref(), cx, move || {
            crate::session_cookies::when_restored(session.as_deref(), load);
        });
    }

    /// Loads `url` once the last run's session cookies are back in the store.
    #[cfg(target_os = "linux")]
    fn load_when_ready(&self, url: &str, cx: &App) {
        use webkit2gtk::WebViewExt as _;
        use wry::WebViewExtUnix as _;
        if !self.loads.borrow_mut().hold(url) {
            return;
        }
        let PageView::System(view) = &self.view;
        let (webview, loads) = (view.read(cx).raw().webview(), self.loads.clone());
        crate::session_cookies::when_restored(self.session.as_deref(), move || {
            let url = loads.borrow_mut().release(Instant::now());
            if let Some(url) = url {
                webview.load_uri(&url);
            }
        });
    }

    /// 로컬 파일 이동 허락 범위를 바꾼다. 웹 주소를 열 때는 그대로 두고, 문서가 바뀌면 거둔다.
    fn allow_files(&self, root: Option<String>) {
        if root.is_some() {
            *self.file_root.lock().unwrap_or_else(|e| e.into_inner()) = root;
        }
    }

    /// The page's own AppKit view, whichever engine draws it. None once a Chromium page closed.
    #[cfg(target_os = "macos")]
    fn native_view(&self, cx: &App) -> Option<objc2::rc::Retained<objc2_app_kit::NSView>> {
        use objc2::Message as _;
        match &self.view {
            PageView::System(view) => {
                let webview = webview(view, cx);
                let view: &objc2_app_kit::NSView = &webview;
                Some(view.retain())
            }
            #[cfg(chromium)]
            PageView::Chromium(page) => page.view(),
        }
    }

    /// 이 이동이 실패했거나 취소됐으면 그 까닭(운영체제 웹뷰의 오류 설명).
    pub fn nav_error(&self, nav: &Navigation) -> Option<String> {
        #[cfg(target_os = "macos")]
        return nav
            .handle
            .as_ref()
            .and_then(crate::browser_nav::failure);
        #[cfg(not(target_os = "macos"))]
        self.loads.borrow().failure(nav.request)
    }

    /// Whether the web view reported that this navigation ended well. macOS has no such report here;
    /// there the address and `loading` tell it.
    pub fn nav_finished(&self, nav: &Navigation) -> bool {
        #[cfg(target_os = "macos")]
        {
            let _ = nav;
            false
        }
        #[cfg(not(target_os = "macos"))]
        self.loads.borrow().finished(nav.request)
    }

    /// 지금 문서의 주소. 아직 열고 있는(commit 전) 주소가 아니라 실제로 보이는 문서의 주소이고,
    /// 같은 문서 안 이동(#, pushState)은 따른다. 열던 이동이 취소·실패해도 주소가 앞서가지 않는다.
    /// When the web view reports no address (its page process ended), the last address it reported.
    /// A linked page is the exception: another page can blank it and write its own content, which must never
    /// show under the address that was there before.
    pub fn url(&self, cx: &App) -> String {
        let page = self.page_url(cx);
        if self.page.is_linked() && !self.page_ended {
            return page;
        }
        shown_url(page, &self.last_url)
    }

    /// The address the web view reports, empty when it has none.
    fn page_url(&self, cx: &App) -> String {
        let raw = match &self.view {
            PageView::System(view) => {
                #[cfg(target_os = "macos")]
                if let Some(url) = crate::browser_nav::committed_url(&webview(view, cx)) {
                    return url;
                }
                // WebKitGTK names the next address early, and a linked page can show what another one wrote until then.
                #[cfg(target_os = "linux")]
                if self.page.is_linked() {
                    return self.page.address();
                }
                view.read(cx).raw()
            }
            #[cfg(chromium)]
            PageView::Chromium(page) => return page.url(),
        };
        // 아직 주소가 없는 웹뷰에서 macOS 웹뷰 라이브러리가 unwrap으로 멈춘다(앱 전체가 죽음). 빈 주소로 본다.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| raw.url()))
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
    }

    pub fn device(&self) -> Device {
        self.device
    }

    pub fn open_devtools(&self, cx: &App) {
        match &self.view {
            PageView::System(view) => view.read(cx).raw().open_devtools(),
            #[cfg(chromium)]
            PageView::Chromium(page) => page.open_devtools(),
        }
    }

    /// The cookies a request to the page's address would carry, HttpOnly ones included.
    pub fn cookies(&self, cx: &App) -> smol::channel::Receiver<serde_json::Value> {
        let url = self.url(cx);
        let cookies = match &self.view {
            PageView::System(view) => view.read(cx).raw().cookies_for_url(&url).unwrap_or_default(),
            #[cfg(chromium)]
            PageView::Chromium(page) => return page.cookies(&url),
        };
        let cookies = serde_json::Value::Array(
            cookies
                .iter()
                .map(|c| {
                    serde_json::json!({
                        "name": c.name(),
                        "value": c.value(),
                        "domain": c.domain().unwrap_or_default(),
                        "path": c.path().unwrap_or_default(),
                        "httpOnly": c.http_only().unwrap_or(false),
                        "secure": c.secure().unwrap_or(false),
                    })
                })
                .collect(),
        );
        let (sender, receiver) = smol::channel::bounded(1);
        sender.try_send(cookies).ok();
        receiver
    }

    /// Goes one step back or forward in the history; `started` is false at its end.
    #[cfg(target_os = "macos")]
    fn go(&self, back: bool, cx: &App) -> Navigation {
        match &self.view {
            PageView::System(view) => {
                let nav = crate::browser_nav::go(&webview(view, cx), back);
                self.allow_files(nav.expect.as_deref().and_then(file_root));
                nav
            }
            #[cfg(chromium)]
            PageView::Chromium(page) => match page.history(back) {
                Some(expect) => {
                    // Before the step: the engine may ask about it at once.
                    self.allow_files(file_root(&expect));
                    page.go(back, expect)
                }
                None => Navigation { started: false, expect: None, handle: None },
            },
        }
    }

    /// Moves in the page history; `started` is false when there is no page to go to.
    #[cfg(target_os = "linux")]
    fn go(&self, back: bool, cx: &App) -> Navigation {
        use webkit2gtk::{BackForwardListExt as _, BackForwardListItemExt as _, WebViewExt as _};
        use wry::WebViewExtUnix as _;
        let webview = match &self.view {
            PageView::System(view) => view.read(cx).raw().webview(),
        };
        let item = webview
            .back_forward_list()
            .and_then(|list| if back { list.back_item() } else { list.forward_item() });
        let Some(item) = item else {
            return Navigation { started: false, expect: None, request: 0 };
        };
        #[cfg(not(script_world))]
        self.marks.navigating();
        let expect = item.uri().map(|uri| uri.to_string());
        let request = self.loads.borrow_mut().request(expect.as_deref(), Instant::now());
        if back {
            webview.go_back();
        } else {
            webview.go_forward();
        }
        Navigation { started: true, expect, request }
    }

    /// Moves in the page history; `started` is false when there is no page to go to. WebView2 does
    /// not tell the address, so the end of the load answers.
    #[cfg(target_os = "windows")]
    fn go(&self, back: bool, cx: &App) -> Navigation {
        use wry::WebViewExtWindows as _;
        let webview = match &self.view {
            PageView::System(view) => view.read(cx).raw().webview(),
        };
        let mut can = windows::core::BOOL::default();
        // SAFETY: WebView2 public API on the UI thread.
        let asked = unsafe { if back { webview.CanGoBack(&mut can) } else { webview.CanGoForward(&mut can) } };
        if asked.is_err() || !can.as_bool() {
            return Navigation { started: false, expect: None, request: 0 };
        }
        #[cfg(not(script_world))]
        self.marks.navigating();
        let request = self.loads.borrow_mut().request(None, Instant::now());
        // SAFETY: as above.
        let went = unsafe { if back { webview.GoBack() } else { webview.GoForward() } };
        Navigation { started: went.is_ok(), expect: None, request }
    }

    pub fn back(&self, cx: &mut App) -> Navigation {
        #[cfg(target_os = "macos")]
        return self.go(true, cx);
        #[cfg(not(target_os = "macos"))]
        self.go(true, cx)
    }

    pub fn forward(&self, cx: &mut App) -> Navigation {
        #[cfg(target_os = "macos")]
        return self.go(false, cx);
        #[cfg(not(target_os = "macos"))]
        self.go(false, cx)
    }

    pub fn set_device(&mut self, device: Device, cx: &mut Context<Self>) {
        self.device = device;
        self.device_menu = false;
        // A hidden tab is not drawn, so drawing would never give its page the new size.
        if !self.shown {
            self.size_hidden_page(true, cx).ok();
        }
        cx.notify();
    }

    /// The page's CSS width with the current device size, for the agent's `device` answer.
    pub fn viewport_width(&self) -> Option<f32> {
        viewport_width(self.device, self.area.get().0, self.base_zoom)
    }

    /// Sizes a hidden tab's page for its device and keeps it out of the window (`park`). The
    /// page's real size matters even unseen: agents read and capture it. `to_pane` gives Fit the
    /// last drawn page area, for a tab switched back to Fit while hidden.
    #[cfg(target_os = "macos")]
    fn size_hidden_page(&mut self, to_pane: bool, cx: &mut Context<Self>) -> wry::Result<()> {
        use wry::WebViewExtMacOS as _;
        let pane = to_pane.then(|| self.area.get());
        let device = hidden_page_size(self.device, self.base_zoom, pane);
        if device.is_some() {
            self.apply_zoom(self.base_zoom, cx);
        }
        let view = match &self.view {
            PageView::System(view) => view.read(cx),
            #[cfg(chromium)]
            PageView::Chromium(page) => {
                let area = self.area.get();
                let area = (f64::from(area.0), f64::from(area.1));
                let (width, height) = park_size(device, page.size(), area, None);
                page.focus_app();
                page.park(width, height);
                return Ok(());
            }
        };
        let page = view.raw().webview();
        keep_focus(Some(&page), || park(view, &page, self.area.get(), device))
    }

    /// Sizes a hidden tab's page for its device; see the macOS version for `to_pane`.
    #[cfg(not(target_os = "macos"))]
    fn size_hidden_page(&mut self, to_pane: bool, cx: &mut Context<Self>) -> wry::Result<()> {
        let pane = to_pane.then(|| self.area.get());
        let Some((width, height)) = hidden_page_size(self.device, self.base_zoom, pane) else {
            return Ok(());
        };
        self.apply_zoom(self.base_zoom, cx);
        let view = match &self.view {
            PageView::System(view) => view.read(cx),
        };
        view.set_bounds(wry::Rect {
            position: wry::dpi::LogicalPosition::new(0., 0.).into(),
            size: wry::dpi::LogicalSize::new(width, height).into(),
        })
    }

    pub fn cycle_device(&mut self, cx: &mut Context<Self>) {
        self.set_device(self.device.next(), cx);
    }

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// 지금 주소의 파비콘. 아직 못 받았거나 다른 사이트로 옮겼으면 None.
    pub fn favicon(&self, cx: &App) -> Option<Arc<Image>> {
        let (origin, image) = self.favicon.as_ref()?;
        same_origin(&self.url(cx), origin).then(|| image.clone())
    }

    pub fn set_hints(&mut self, hints: Option<ShownHints>, cx: &mut Context<Self>) {
        if self.hints != hints {
            self.hints = hints;
            cx.notify();
        }
    }

    /// 다른 탭을 보는 동안 운영체제 웹뷰를 치운다. 치우지 않으면 다른 탭 위에 남는다.
    /// macOS는 숨기지 않고 창 왼쪽 밖에 둔다(`park`). 숨긴 WKWebView는 WebKit이 숨은 페이지로 보아
    /// 타이머·rAF를 늦춰, 에이전트가 뒤에서 다루는 탭이 느려진다. 다시 보일 때는 그리기가 자리를 되돌린다.
    /// 치울 때 키 입력 자리를 앱 화면으로 돌리는데(focus_parent), 키 입력이 이 페이지에
    /// 있지 않았으면(다른 칸의 페이지에서 치는 중이면) 그 자리를 그대로 둔다.
    /// A tab whose page process ended while hidden reloads its page when shown.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.shown != shown {
            self.unsettle_question(cx);
            if shown {
                // A login card that comes into view with the tab starts over.
                self.login_asks.shown_at = Some(Instant::now());
                self.restore_lost_page(cx);
            }
            self.shown = shown;
            #[cfg(target_os = "macos")]
            if shown {
                match &self.view {
                    PageView::System(view) => {
                        let page = webview(view, cx);
                        let _ = keep_focus(Some(&page), || view.read(cx).set_visible(true));
                    }
                    #[cfg(chromium)]
                    PageView::Chromium(page) => page.unpark(),
                }
            }
            #[cfg(not(target_os = "macos"))]
            match &self.view {
                PageView::System(view) => view.read(cx).set_visible(shown).ok(),
            };
            #[cfg(target_os = "windows")]
            self.hide_behind_panel(cx);
            if !shown {
                self.size_hidden_page(false, cx).ok();
            }
            // A hidden tab's drawings could show over the tab in view, so the page keeps them
            // unpainted until its tab is seen again.
            drop(self.eval(&drawings_shown_script(shown), cx));
        }
    }

    /// Whether this tab is in view; `browser draw` passes it so a drawing on a hidden tab waits.
    pub fn shown(&self) -> bool {
        self.shown
    }

    /// `COZZLE_TEST_INPUT` `load-html`: shows `html` as if `url` had served it, so an https page needs no
    /// server or certificate.
    #[cfg(all(debug_assertions, target_os = "macos"))]
    pub(crate) fn load_test_html(&self, url: &str, html: &str, cx: &App) {
        // Another engine's view does not take the message below.
        #[cfg_attr(not(chromium), allow(irrefutable_let_patterns))]
        let PageView::System(view) = &self.view else {
            return;
        };
        let view = webview(view, cx);
        let (url, html) = (objc2_foundation::NSString::from_str(url), objc2_foundation::NSString::from_str(html));
        let Some(url) = objc2_foundation::NSURL::URLWithString(&url) else {
            return;
        };
        // SAFETY: WKWebView public API on the main thread.
        unsafe {
            let _: Option<objc2::rc::Retained<objc2::runtime::AnyObject>> =
                objc2::msg_send![&*view, loadHTMLString: &*html, baseURL: &*url];
        }
    }

    /// 화면 확인용(`COZZLE_TEST_INPUT` `dump`): 운영체제 웹뷰가 보이는지와 그 자리.
    #[cfg(debug_assertions)]
    pub(crate) fn page_state(&self, window: &Window, cx: &App) -> serde_json::Value {
        let (visible, b) = match &self.view {
            PageView::System(view) => (view.read(cx).visible(), view.read(cx).bounds()),
            #[cfg(chromium)]
            PageView::Chromium(page) => (true, page.bounds()),
        };
        serde_json::json!({
            "shown": self.shown,
            // gpui는 창 밖에 치운 웹뷰도 보이는 것으로 안다. 창에서 보이는지를 적는다.
            "visible": visible && self.shown,
            "bounds": [f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)],
            "focused": self.focus.is_focused(window)
                || self.address.read(cx).focus_handle(cx).is_focused(window),
            "native": self.native_frame(cx),
            "passkey_notice": self.passkey_notice.map(|b| format!("{b:?}")),
            "save_offer": self.sign_in.offer.as_ref().map(|o| o.origin.clone()),
            "save_offer_username": self.sign_in.offer.as_ref().map(|o| o.username.to_string()),
            "page_tools": self.page_tools.dump(),
            "marks": self.marks_dump(cx),
            "address": self.address.read(cx).value().to_string(),
            "url": self.url(cx),
            "panel": self.is_panel,
            "header": crate::linked_pages::shown_origin(&self.url(cx)),
            "near_script": self.page.is_near_script(),
            "moving": self.page.is_moving(),
            "on_top": self.is_on_top_at_center(cx),
            "under_overlay": self.is_under_overlay(cx),
        })
    }

    /// Whether a press on the middle of the page would count as one on it (`user_pressed`).
    #[cfg(all(debug_assertions, target_os = "macos"))]
    fn is_on_top_at_center(&self, cx: &App) -> Option<bool> {
        let page = self.native_view(cx)?;
        let frame = page.convertRect_toView(page.bounds(), None);
        let center = objc2_foundation::NSPoint::new(
            frame.origin.x + frame.size.width / 2.,
            frame.origin.y + frame.size.height / 2.,
        );
        Some(is_on_top(&*page.window()?, &page, center))
    }

    /// Whether the view with cozzle's menus and request cards lies above the page. A press cannot tell in a window
    /// that is covered: gpui passes that view its hitboxes only with a presented frame.
    #[cfg(all(debug_assertions, target_os = "macos"))]
    fn is_under_overlay(&self, cx: &App) -> Option<bool> {
        let overlay = objc2::runtime::AnyClass::get(c"GPUIOverlayView")?;
        let mut view = self.native_view(cx)?;
        loop {
            // SAFETY: main thread; only reads the view tree.
            let parent = unsafe { view.superview() }?;
            // Bottom to top.
            let siblings = parent.subviews();
            let is_overlay = |view: &objc2_app_kit::NSView| objc2_foundation::NSObjectProtocol::isKindOfClass(view, overlay);
            if let Some(above) = siblings.iter().position(|sibling| is_overlay(&sibling)) {
                return Some(siblings.iter().position(|sibling| sibling == view)? < above);
            }
            view = parent;
        }
    }

    #[cfg(all(debug_assertions, not(target_os = "macos")))]
    fn is_on_top_at_center(&self, _: &App) -> Option<bool> {
        None
    }

    #[cfg(all(debug_assertions, not(target_os = "macos")))]
    fn is_under_overlay(&self, _: &App) -> Option<bool> {
        None
    }

    /// 운영체제 웹뷰의 실제 자리(창 왼쪽 위 원점, [x, y, 너비, 높이])와 숨김. gpui가 아는 자리와 어긋나는지 본다.
    #[cfg(all(debug_assertions, target_os = "macos"))]
    fn native_frame(&self, cx: &App) -> serde_json::Value {
        let Some(view) = self.native_view(cx) else {
            return serde_json::Value::Null;
        };
        let Some(window) = view.window() else {
            return serde_json::Value::Null;
        };
        let Some(content) = window.contentView() else {
            return serde_json::Value::Null;
        };
        let f = view.convertRect_toView(view.bounds(), None);
        let h = content.frame().size.height;
        serde_json::json!({
            "frame": [f.origin.x, h - f.origin.y - f.size.height, f.size.width, f.size.height],
            "hidden": out_of_view(&view),
        })
    }

    #[cfg(all(debug_assertions, not(target_os = "macos")))]
    fn native_frame(&self, _: &App) -> serde_json::Value {
        serde_json::Value::Null
    }

    /// The element that places the page in the tab.
    fn page_frame(&self) -> WebFrame {
        match &self.view {
            PageView::System(view) => WebFrame::new("browser-page").webview(view.clone()),
            #[cfg(chromium)]
            PageView::Chromium(page) => WebFrame::new("browser-page").child(page.element()),
        }
    }

    /// 기기 크기에 맞춰 페이지 배율을 바꾼다. CSS 너비가 기기 너비가 되도록 줄인다.
    fn apply_zoom(&mut self, zoom: f64, cx: &App) {
        if (self.zoom - zoom).abs() > 0.001 {
            self.zoom = zoom;
            match &self.view {
                PageView::System(view) => view.read(cx).set_zoom(zoom).ok(),
                #[cfg(chromium)]
                PageView::Chromium(page) => {
                    page.set_zoom(zoom);
                    Some(())
                }
            };
        }
    }
}

/// 탭 위에 보이는 페이지 대화상자 카드와 prompt 글 칸.
#[cfg(page_dialogs)]
struct DialogCard {
    card: crate::js_dialogs::Card,
    input: Option<Entity<InputState>>,
    _enter: Option<Subscription>,
}

#[cfg(page_dialogs)]
impl Browser {
    /// 대화상자가 뜨거나 닫힌 뒤 카드·prompt 칸·키 입력 자리를 맞춘다.
    /// 이 탭이 키 입력을 쥐고 있을 때만 카드로 옮긴다. 다른 칸에서 치던 글을 빼앗지 않게.
    fn sync_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let card = crate::js_dialogs::card(self.webview_ptr(cx));
        if self.dialog.as_ref().map(|d| &d.card) == card.as_ref() {
            return;
        }
        let had_focus = self.focus.contains_focused(window, cx);
        let Some(card) = card else {
            self.dialog = None;
            if had_focus {
                self.focus.focus(window, cx);
            }
            return;
        };
        let (input, enter) = match &card.default_text {
            Some(text) if card.kind == "prompt" => {
                let text = text.clone();
                let input = cx.new(|cx| {
                    let mut state = InputState::new(window, cx);
                    state.set_value(text, window, cx);
                    state
                });
                let enter = cx.subscribe_in(
                    &input,
                    window,
                    |this: &mut Self, _, event: &InputEvent, window, cx| {
                        if let InputEvent::PressEnter { .. } = event {
                            this.answer_dialog(true, false, window, cx);
                        }
                    },
                );
                (Some(input), Some(enter))
            }
            _ => (None, None),
        };
        if had_focus {
            // 페이지(운영체제 웹뷰)가 쥔 키 입력을 앱 화면으로 돌린다.
            self.focus_app(cx);
            match &input {
                Some(input) => input.update(cx, |i, cx| {
                    i.focus(window, cx);
                    i.select_all(window, cx);
                }),
                None => self.dialog_focus.focus(window, cx),
            }
        }
        self.dialog = Some(DialogCard {
            card,
            input,
            _enter: enter,
        });
    }

    fn answer_dialog(&mut self, accept: bool, mute: bool, _: &mut Window, cx: &mut Context<Self>) {
        let text = self
            .dialog
            .as_ref()
            .and_then(|d| d.input.as_ref())
            .map(|i| i.read(cx).value().to_string());
        // 닫히면 `js_dialogs`가 이 탭을 깨워 sync_dialog가 카드를 치운다.
        crate::js_dialogs::answer_card(self.webview_ptr(cx), accept, text, mute);
    }

    /// 주소 줄 아래 카드. 페이지 위에 띄우면 운영체제 웹뷰가 덮으므로 페이지 칸을 밀어낸다.
    fn dialog_view(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let dialog = self.dialog.as_ref()?;
        let card = &dialog.card;
        let text_button = |id: &'static str, label: &'static str, primary: bool| {
            div()
                .id(id)
                .flex_shrink_0()
                .px(px(10.))
                .py(px(4.))
                .rounded(px(6.))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .when(primary, |b| b.bg(theme::accent()).text_color(theme::text()))
                // One hover style only: setting it twice panics in debug builds and drops the first in release.
                .hover(move |s| {
                    let s = s.opacity(0.9);
                    if primary { s } else { s.bg(theme::tab_strip()) }
                })
                .child(label)
        };
        let prompt = card.kind == "prompt";
        Some(
            div()
                .id("page-dialog")
                .track_focus(&self.dialog_focus)
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(8.))
                .px(px(12.))
                .py(px(10.))
                .border_b_1()
                .border_color(theme::border())
                .bg(theme::selection())
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    match event.keystroke.key.as_str() {
                        // prompt 칸의 Enter는 칸이 따로 알린다.
                        "enter" if !prompt => this.answer_dialog(true, false, window, cx),
                        "escape" => this.answer_dialog(false, false, window, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text_secondary())
                        .truncate()
                        .child(card.origin.clone()),
                )
                .child(
                    div()
                        .id("page-dialog-message")
                        .max_h(px(160.))
                        .overflow_y_scroll()
                        .text_size(px(13.))
                        .child(card.message.clone()),
                )
                .children(dialog.input.as_ref().map(Input::new))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .when(card.suppressible, |row| {
                            row.child(
                                text_button("page-dialog-mute", tr("dialog.suppress"), false)
                                    .text_color(theme::text_secondary())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.answer_dialog(false, true, window, cx)
                                    })),
                            )
                        })
                        .child(div().flex_1())
                        .when(card.kind != "alert", |row| {
                            row.child(
                                text_button("page-dialog-cancel", tr("common.cancel"), false)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.answer_dialog(false, false, window, cx)
                                    })),
                            )
                        })
                        .child(
                            text_button("page-dialog-ok", tr("common.ok"), true).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.answer_dialog(true, false, window, cx)
                                }),
                            ),
                        ),
                ),
        )
    }
}

/// An agent's request to use or save a login. Only a mouse click on its card answers it.
struct LoginAsk {
    id: u64,
    title: String,
    message: String,
    answer: smol::channel::Sender<bool>,
}

/// How long a newly shown request ignores Allow, so a click aimed at the card before it is not
/// taken as approval of the one that replaced it.
const LOGIN_ASK_SETTLE: Duration = Duration::from_millis(500);

/// A tab's login requests. The card shows the first; its buttons answer that request by id only.
#[derive(Default)]
struct LoginAsks {
    list: Vec<LoginAsk>,
    next_id: u64,
    /// When the first request took the card.
    shown_at: Option<Instant>,
}

impl LoginAsks {
    /// Queues a request. The same request while one is waiting gets a closed receiver, which the
    /// caller reads as a denial.
    fn push(&mut self, title: String, message: String, now: Instant) -> smol::channel::Receiver<bool> {
        let (answer, receiver) = smol::channel::bounded(1);
        if self.list.iter().any(|a| a.title == title && a.message == message) {
            return receiver;
        }
        if self.list.is_empty() {
            self.shown_at = Some(now);
        }
        self.next_id += 1;
        self.list.push(LoginAsk {
            id: self.next_id,
            title,
            message,
            answer,
        });
        receiver
    }

    fn first(&self) -> Option<&LoginAsk> {
        self.list.first()
    }

    /// Answers request `id` if the card still shows it. Allow also needs the card to have shown it
    /// for `LOGIN_ASK_SETTLE`.
    fn answer(&mut self, id: u64, allow: bool, now: Instant) -> bool {
        let shows_it = self.list.first().is_some_and(|a| a.id == id);
        let settled = self
            .shown_at
            .is_some_and(|at| now.saturating_duration_since(at) >= LOGIN_ASK_SETTLE);
        if !shows_it || (allow && !settled) {
            return false;
        }
        self.list.remove(0).answer.try_send(allow).ok();
        self.shown_at = Some(now);
        true
    }
}

/// A real pointer click. A page can forge key events (`PageKey::trusted`) but not a click on the app's
/// own view, so approval never comes from the keyboard.
fn pointer_click(event: &ClickEvent) -> bool {
    matches!(event, ClickEvent::Mouse(_))
}

impl Browser {
    /// Asks the user in a card above this tab's page. The receiver gets the answer, or closes
    /// unanswered when the tab closes.
    pub fn ask_login(
        &mut self,
        title: String,
        message: String,
        cx: &mut Context<Self>,
    ) -> smol::channel::Receiver<bool> {
        cx.notify();
        self.login_asks.push(title, message, Instant::now())
    }

    /// Above the page, not over it: an OS web view would cover an overlay. No focus or key handler,
    /// so neither Allow nor Deny can be pressed from the keyboard.
    fn login_ask_view(&self, cx: &mut Context<Self>) -> Option<Div> {
        let ask = self.login_asks.first()?;
        let id = ask.id;
        let text_button = |id: &'static str, label: &'static str, primary: bool| {
            div()
                .id(id)
                .flex_shrink_0()
                .px(px(10.))
                .py(px(4.))
                .rounded(px(6.))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .when(primary, |b| b.bg(theme::accent()).text_color(theme::text()))
                .hover(move |s| {
                    let s = s.opacity(0.9);
                    if primary { s } else { s.bg(theme::tab_strip()) }
                })
                .child(label)
        };
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(8.))
                .px(px(12.))
                .py(px(10.))
                .border_b_1()
                .border_color(theme::border())
                .bg(theme::selection())
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(ask.title.clone()),
                )
                .child(div().text_size(px(13.)).child(ask.message.clone()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(div().flex_1())
                        .child(
                            text_button("login-ask-deny", tr("app.login.deny"), false).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.login_asks.answer(id, false, Instant::now());
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            text_button("login-ask-allow", tr("app.login.allow"), true).on_click(
                                cx.listener(move |this, event: &ClickEvent, _, cx| {
                                    if pointer_click(event) {
                                        this.login_asks.answer(id, true, Instant::now());
                                        cx.notify();
                                    }
                                }),
                            ),
                        ),
                ),
        )
    }
}

impl Browser {
    pub fn design(&self) -> bool {
        self.design
    }

    /// Turns Design Mode on or off in cozzle's own page script (separate world, so not on Linux).
    pub fn set_design(&mut self, on: bool, cx: &mut Context<Self>) {
        let on = if on && !crate::policy::current().design_mode() {
            cx.emit(Design::Off);
            false
        } else {
            on
        };
        self.design = on;
        if !on {
            self.design_card = None;
        }
        #[cfg(script_world)]
        drop(self.eval_in_world(
            &format!("window.__cozzleDesign ? window.__cozzleDesign({on}) : 'none'"),
            world::WORLD,
            cx,
        ));
        cx.notify();
    }

    /// A pick from the page: refused on a document with a filled saved login (like the commands
    /// outside `ALLOWED_AFTER_FILL`), otherwise cropped to a screenshot and shown with a field for
    /// the user's instruction.
    #[cfg(script_world)]
    fn design_picked(
        &mut self,
        pick: crate::browser_design::Pick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.design {
            return;
        }
        let filled = self.filled_check(false, cx);
        cx.spawn_in(window, async move |this, cx| {
            // No answer counts as filled, the locking side.
            if filled.recv().await.ok().as_deref() != Some("false") {
                this.update(cx, |_, cx| cx.emit(Design::Blocked)).ok();
                return;
            }
            let (sender, shot) = smol::channel::bounded(1);
            let rect = pick.rect;
            let taken = this.update(cx, |this, cx| match rect {
                Some(rect) => this.screenshot(Some(rect), move |r| drop(sender.try_send(r.ok())), cx),
                None => drop(sender.try_send(None)),
            });
            if taken.is_err() {
                return;
            }
            let mut pick = pick;
            pick.shot = shot.recv().await.ok().flatten();
            this.update_in(cx, |this, window, cx| this.show_design_card(pick, window, cx))
                .ok();
        })
        .detach();
    }

    #[cfg(script_world)]
    fn show_design_card(
        &mut self,
        pick: crate::browser_design::Pick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr("browser.design.placeholder"))
        });
        let enter = cx.subscribe_in(
            &input,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.send_design(window, cx);
                }
            },
        );
        // Take the keyboard from the page so the instruction goes into the field.
        self.focus_app(cx);
        input.update(cx, |i, cx| i.focus(window, cx));
        self.design_card = Some(DesignCard {
            pick,
            input,
            _enter: enter,
        });
        cx.notify();
    }

    fn send_design(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.design_card.take() else {
            return;
        };
        let instruction = card.input.read(cx).value().to_string();
        cx.emit(Design::Send(crate::browser_design::note(
            &card.pick,
            &instruction,
        )));
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn cancel_design(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.design_card = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// The card under the address bar; over the page the system web view would cover it.
    fn design_view(&self, cx: &mut Context<Self>) -> Option<Div> {
        let card = self.design_card.as_ref()?;
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(6.))
                .border_b_1()
                .border_color(theme::border())
                .bg(theme::selection())
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        this.cancel_design(window, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(
                    div()
                        .flex_shrink_0()
                        .max_w(px(220.))
                        .truncate()
                        .text_size(px(12.))
                        .font_family(theme::mono_font())
                        .text_color(theme::text_secondary())
                        .child(card.pick.label()),
                )
                .child(div().flex_1().min_w(px(0.)).child(Input::new(&card.input)))
                .child(
                    div()
                        .id("design-send")
                        .flex_shrink_0()
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .bg(theme::accent())
                        .text_color(theme::text())
                        .hover(|s| s.opacity(0.9))
                        .child(tr("browser.design.send"))
                        .on_click(cx.listener(|this, _, window, cx| this.send_design(window, cx))),
                )
                .child(
                    div()
                        .id("design-cancel")
                        .flex_shrink_0()
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .text_size(px(12.))
                        .hover(|s| s.bg(theme::tab_strip()))
                        .child(tr("common.cancel"))
                        .on_click(cx.listener(|this, _, window, cx| this.cancel_design(window, cx))),
                ),
        )
    }
}

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_question_focus(window, cx);
        if self.is_panel {
            return self.render_panel(cx);
        }
        let hints = self.hints;
        // Shown so Reload visibly does something even when the same page comes back at once.
        let loading = self.loading(cx);
        if loading {
            self.redraw_while_loading(cx);
        }
        let button = |id, name, label| toolbar_button(id, name, label, hints);
        let page = self.page_area(cx);
        let area_w = self.area.get().0;

        // 기기 고르기는 주소 줄 안에 펼친다. 페이지 위에 띄우면 운영체제 웹뷰가 덮어 버린다.
        let device_choices = self.device_menu.then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(2.))
                .children(Device::ALL.into_iter().map(|device| {
                    let on = device == self.device;
                    div()
                        .id(SharedString::from(format!("device-{device:?}")))
                        .h(px(28.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .rounded(px(6.))
                        .text_size(px(12.))
                        .when(on, |d| d.bg(theme::accent()))
                        .when(!on, |d| d.hover(|s| s.bg(theme::selection())))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_device(device, cx)))
                        .child(
                            svg()
                                .path(format!("icons/{}.svg", device.icon()))
                                .size(px(14.))
                                .text_color(theme::text()),
                        )
                        .child(device.label())
                }))
        });

        let tools_badge = self.page_tools_badge(area_w, cx);
        let marks_button = self.marks_button(cx);

        div()
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if this.page_tools_open() && event.keystroke.key == "escape" {
                    this.close_page_tools();
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(
                div()
                    .h(px(BAR_HEIGHT))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .px(px(8.))
                    .border_b_1()
                    .border_color(theme::border())
                    .child(
                        button("browser-back", "arrow-left", tr("shortcuts.go_back"))
                            .on_click(cx.listener(|this, _, _, cx| drop(this.back(cx)))),
                    )
                    .child(
                        button("browser-forward", "arrow-right", tr("shortcuts.go_forward"))
                            .on_click(cx.listener(|this, _, _, cx| drop(this.forward(cx)))),
                    )
                    .child(
                        button(
                            "browser-reload",
                            if loading { "loader" } else { "rotate-cw" },
                            tr("shortcuts.reload"),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            drop(this.reload(cx));
                            cx.notify();
                        })),
                    )
                    .when(self.login_menu, |bar| {
                        bar.child(
                            div()
                                .flex_1()
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(2.))
                                .children(self.logins.iter().enumerate().map(|(i, login)| {
                                    let login = login.clone();
                                    div()
                                        .id(("login-choice", i))
                                        .h(px(28.))
                                        .px(px(8.))
                                        .flex()
                                        .items_center()
                                        .rounded(px(6.))
                                        .text_size(px(12.))
                                        .hover(|s| s.bg(theme::selection()))
                                        .child(login.username.clone())
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.fill_login(&login, cx)
                                        }))
                                })),
                        )
                    })
                    .when(!self.device_menu && !self.login_menu, |bar| {
                        bar.child(
                            div()
                                .flex_1()
                                .relative()
                                .mx(px(6.))
                                .capture_any_mouse_down(cx.listener(|this, _, window, cx| {
                                    this.note_tools_press();
                                    this.select_address_on_up =
                                        !this.address.read(cx).focus_handle(cx).is_focused(window);
                                }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        // 페이지가 키보드를 쥐고 있으면 글자가 주소 칸으로 오지 않는다.
                                        this.focus_app(cx);
                                    }),
                                )
                                .on_mouse_up(
                                    MouseButton::Left,
                                    cx.listener(|this, _, window, cx| {
                                        // 처음 누르면 주소 전체를 고른다. 끌어서 고른 범위는 그대로 둔다.
                                        if std::mem::take(&mut this.select_address_on_up) {
                                            this.address.update(cx, |input, cx| {
                                                if input.selected_range().is_empty() {
                                                    input.select_all(window, cx);
                                                }
                                            });
                                        }
                                    }),
                                )
                                .child(Input::new(&self.address).when_some(tools_badge, Input::prefix))
                                .children(hints.and_then(|held| key_badge(tr("shortcuts.focus_address"), held))),
                        )
                    })
                    .when(!self.logins.is_empty(), |bar| {
                        bar.child(
                            button("browser-login", "key-round", tr("browser.tip.fill_login"))
                                .when(self.login_menu, |b| b.bg(theme::selection()))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let [only] = this.logins.as_slice() {
                                        let only = only.clone();
                                        this.fill_login(&only, cx);
                                    } else {
                                        this.login_menu = !this.login_menu;
                                        this.device_menu = false;
                                        cx.notify();
                                    }
                                })),
                        )
                    })
                    .when(self.device_menu && !self.login_menu, |bar| {
                        // A narrow pane cannot fit every device: scroll sideways instead of clipping.
                        bar.child(
                            div()
                                .id("device-choices")
                                .flex_1()
                                .min_w_0()
                                .overflow_x_scroll()
                                .flex()
                                .child(div().flex_none().mx_auto().children(device_choices)),
                        )
                    })
                    .children(marks_button)
                    .when(cfg!(script_world), |bar| {
                        bar.child(
                            button(
                                "browser-design",
                                "square-dashed-mouse-pointer",
                                tr("browser.tip.design"),
                            )
                            .when(self.design, |b| b.bg(theme::selection()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let on = !this.design;
                                this.set_design(on, cx)
                            })),
                        )
                    })
                    .child(
                        button(
                            "browser-device",
                            self.device.icon(),
                            tr("shortcuts.cycle_device"),
                        )
                        .when(self.device != Device::Fit, |b| b.bg(theme::selection()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.device_menu = !this.device_menu;
                            this.login_menu = false;
                            cx.notify();
                        })),
                    ),
            )
            .children(self.bars(cx))
            .child(page)
    }
}

impl Browser {
    /// What shows between the address bar, or the header of a pop-up, and the page. Never over the page, which
    /// could then pass for cozzle.
    fn bars(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        #[cfg(page_dialogs)]
        let dialog = self.dialog_view(cx);
        #[cfg(not(page_dialogs))]
        let dialog: Option<Stateful<Div>> = None;
        let bars = [
            self.passkey_view(cx).map(IntoElement::into_any_element),
            self.render_save_offer(cx).map(IntoElement::into_any_element),
            self.login_ask_view(cx).map(IntoElement::into_any_element),
            dialog.map(IntoElement::into_any_element),
            self.design_view(cx).map(IntoElement::into_any_element),
            self.page_tools_list(cx).map(IntoElement::into_any_element),
            self.question_bar(),
            self.marks_list(cx),
        ];
        bars.into_iter().flatten().collect()
    }

    fn passkey_view(&self, cx: &mut Context<Self>) -> Option<Div> {
        let block = self.passkey_notice?;
        Some(
            div()
                .h(px(32.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .border_b_1()
                .border_color(theme::border())
                .bg(theme::selection())
                .text_size(px(12.))
                .child(
                    svg()
                        .path("icons/key.svg")
                        .size(px(14.))
                        .flex_shrink_0()
                        .text_color(theme::text_secondary()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .child(block.message()),
                )
                .child(
                    div()
                        .id("passkey-external")
                        .flex_shrink_0()
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .bg(theme::accent())
                        .text_color(theme::text())
                        .font_weight(FontWeight::MEDIUM)
                        .hover(|s| s.opacity(0.9))
                        .child(tr("browser.passkey.open_external"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let url = this.url(cx);
                            if url.starts_with("https://") || url.starts_with("http://") {
                                cx.open_url(&url);
                            }
                            this.passkey_notice = None;
                            cx.notify();
                        })),
                )
                .child(
                    toolbar_button("passkey-dismiss", "x", tr("browser.tip.dismiss"), self.hints).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.passkey_notice = None;
                            cx.notify();
                        }),
                    ),
                ),
        )
    }

    /// The page in the space it has, with its pop-up over it.
    fn page_area(&mut self, cx: &mut Context<Self>) -> Div {
        // 기기 크기면 페이지 칸 안에 맞춰 줄이고 가운데 둔다.
        let (area_w, area_h) = self.area.get();
        let (frame, size) = match self.device.size() {
            Some(device) if area_w > 0. => {
                let (scale, w, h) = fit(device, (area_w, area_h));
                self.apply_zoom(scale as f64 * self.base_zoom, cx);
                (self.page_frame().w(px(w)).h(px(h)), (w, h))
            }
            _ => {
                self.apply_zoom(self.base_zoom, cx);
                (self.page_frame().size_full(), (area_w, area_h))
            }
        };
        let frame = frame.children(self.marks_above(size, cx));
        // A hitbox cursor never shows here: GPUI's window composition hides every hitbox under
        // the native page from hover, so the app would fall back to an arrow. Ask for the page's
        // cursor window-wide while the mouse is on the page, and redraw when it moves on or off.
        let cursor = self.cursor;
        // Weak, because the closures of the last frame stay until the next one, which a covered window may not draw
        // for long. The Chromium engine ends a page only when its view is freed.
        #[cfg(target_os = "macos")]
        let page = self.native_view(cx).map(|page| objc2::rc::Weak::from_retained(&page));
        // The system web view is told by its `WebFrame`.
        #[cfg(chromium)]
        if let PageView::Chromium(page) = &self.view {
            page.set_dark(gpui_cn::ActiveTheme::theme(&**cx).is_dark());
        }
        let on_page = move |bounds: Bounds<Pixels>, at: Point<Pixels>| {
            #[cfg(target_os = "macos")]
            let page_on_top = page.as_ref().and_then(|page| page.load()).is_some_and(|page| page_on_top(&page));
            #[cfg(not(target_os = "macos"))]
            let page_on_top = true;
            mouse_on_page(bounds, at, page_on_top)
        };
        #[cfg(target_os = "macos")]
        let this = cx.weak_entity();
        let frame = frame.child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let painted_on_page = on_page(bounds, window.mouse_position());
                    if painted_on_page {
                        window.set_window_cursor_style(cursor);
                    }
                    #[cfg(target_os = "macos")]
                    window.on_mouse_event(step_with_side_button(this, bounds, on_page.clone()));
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
                        if phase == DispatchPhase::Bubble
                            && on_page(bounds, event.position) != painted_on_page
                        {
                            window.refresh();
                        }
                    });
                },
            )
            .absolute()
            // Without a place of its own it would start below the system web view, which takes the whole height.
            .inset_0(),
        );
        let area = self.area.clone();
        let entity = cx.entity().downgrade();
        let measure = canvas(
            move |bounds, window, _| {
                let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                if area.get() != size {
                    area.set(size);
                    // 크기가 바뀌면 다음 프레임에 다시 맞춘다.
                    window.refresh();
                }
                let _ = &entity;
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();

        let is_behind_panel = cfg!(target_os = "windows") && self.panel.is_some();
        let panel = self.panel.as_ref().and_then(WeakEntity::upgrade).and_then(|panel| {
            let (w, h) = panel_size(panel.read(cx).popup_size?, (area_w, area_h));
            Some(div().absolute().w(px(w)).h(px(h)).child(panel))
        });
        div()
            .flex_1()
            .min_h(px(0.))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .when(self.device != Device::Fit, |d| d.bg(theme::tab_strip()))
            .child(measure)
            // Drawing it would show it again (`hide_behind_panel`).
            .children((!is_behind_panel).then_some(frame))
            .children(panel)
    }

    /// This page as a pop-up over its opener: a header with its real address instead of the address bar.
    ///
    /// The page itself must never go into a `deferred` element. gpui puts a page that is drawn there above all of
    /// cozzle's own drawing, so it would cover request cards and menus. Drawn like any page, it lies above its
    /// opener, because its view is newer. The header and the border are `deferred` to be above the opener's page.
    fn render_panel(&mut self, cx: &mut Context<Self>) -> Div {
        let origin = crate::linked_pages::shown_origin(&self.url(cx));
        let page = self.page_area(cx);
        let header = div()
            .h(px(BAR_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(2.))
            .pl(px(12.))
            .pr(px(4.))
            .border_b_1()
            .border_color(theme::border())
            // Cut at the start, so the part that names the site always shows.
            .child(div().flex_1().min_w(px(0.)).text_size(px(12.)).text_ellipsis_start().child(origin))
            .children(self.marks_button(cx))
            .child(
                toolbar_button("popup-as-tab", "external-link", tr("browser.popup.as_tab"), None)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PopupEvent::OpenAsTab))),
            )
            .child(
                toolbar_button("popup-close", "x", tr("browser.popup.close"), None)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PopupEvent::CloseClicked))),
            );
        let top = div().occlude().flex_shrink_0().bg(theme::background()).child(header).children(self.bars(cx));
        // On Windows the page would cover it.
        let border_at = if cfg!(target_os = "windows") { -1. } else { 0. };
        div()
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(deferred(top))
            .child(page)
            .child(deferred(div().absolute().inset(px(border_at)).border_1().border_color(theme::border())))
    }

    /// The pop-up to draw over this page.
    pub fn set_panel(&mut self, panel: Option<WeakEntity<Browser>>, cx: &mut Context<Self>) {
        if self.panel != panel {
            self.panel = panel;
            self.unsettle_question(cx);
            #[cfg(target_os = "windows")]
            self.hide_behind_panel(cx);
            cx.notify();
        }
    }

    /// On Windows a page covers all that cozzle draws, the header of its pop-up too, so its window hides while a pop-up
    /// shows over it. Only the window: to the page nothing changes, as on macOS, where it shows around the pop-up. The
    /// next frame without the pop-up shows it again.
    #[cfg(target_os = "windows")]
    fn hide_behind_panel(&self, cx: &App) {
        use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};
        use wry::WebViewExtWindows as _;
        if self.panel.is_none() || !self.shown {
            return;
        }
        let PageView::System(view) = &self.view;
        let mut window = windows::Win32::Foundation::HWND::default();
        // SAFETY: the web view's own window, on the UI thread.
        unsafe {
            if view.read(cx).raw().controller().ParentWindow(&mut window).is_ok() {
                let _ = ShowWindow(window, SW_HIDE);
            }
        }
    }

    /// Draws this page as a pop-up over its opener, or as a tab of its own.
    pub fn set_is_panel(&mut self, is_panel: bool, cx: &mut Context<Self>) {
        if self.is_panel != is_panel {
            self.is_panel = is_panel;
            cx.notify();
        }
    }

    /// Whether the app's focus is on this page or its bars.
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx)
    }

    /// Whether the user types into the page itself.
    pub fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        #[cfg(target_os = "macos")]
        if self.has_focus(window, cx)
            && let Some(page) = self.native_view(cx)
            && let Some(responder) = page.window().and_then(|window| window.firstResponder())
        {
            return page_of(&responder).is_some_and(|holder| *holder == *page);
        }
        #[cfg(target_os = "windows")]
        if self.has_focus(window, cx) {
            return self.keyboard.is_held();
        }
        let _ = (window, cx);
        false
    }

    /// Gives the page the keyboard. Only for a page that takes over from one that had it (`has_keyboard`), so
    /// nobody loses the terminal they type in.
    pub fn take_keyboard(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        #[cfg(chromium)]
        if let PageView::Chromium(page) = &self.view {
            return page.focus();
        }
        #[cfg(target_os = "macos")]
        if let Some(page) = self.native_view(cx)
            && let Some(window) = page.window()
        {
            let _allow = AllowFocus::new();
            window.makeFirstResponder(Some(&page));
        }
        #[cfg(target_os = "windows")]
        {
            self.took_keyboard.set(Some(Instant::now()));
            self.give_page_keyboard(cx);
        }
    }

    #[cfg(target_os = "windows")]
    fn give_page_keyboard(&self, cx: &App) {
        let PageView::System(view) = &self.view;
        let view = view.read(cx);
        // A page that a pop-up covered until now is hidden, and a hidden one takes no keyboard.
        view.set_visible(true).and_then(|()| view.raw().focus()).ok();
    }

    /// Takes the keyboard back that the page just took over and lost again: a web view that closes gives it to the app a
    /// moment after its tab went away. When the user has moved on, the app's own focus tells.
    #[cfg(target_os = "windows")]
    fn keep_keyboard(&self, window: &Window, cx: &App) {
        const WEB_VIEW_CLOSES: Duration = Duration::from_secs(1);
        let took_it_now = self.took_keyboard.get().is_some_and(|at| at.elapsed() < WEB_VIEW_CLOSES);
        if took_it_now && self.focus.is_focused(window) && window.is_window_active() {
            self.give_page_keyboard(cx);
        }
    }
}

fn toolbar_button(
    id: &'static str,
    name: &'static str,
    label: &'static str,
    hints: Option<ShownHints>,
) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .size(px(28.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .hover(|s| s.bg(theme::selection()))
        .tooltip(crate::app::tip(label))
        .child(
            svg()
                .path(format!("icons/{name}.svg"))
                .size(px(15.))
                .text_color(theme::text_secondary()),
        )
        .children(hints.and_then(|held| key_badge(label, held)))
}

/// Runs JavaScript in the page of `webview` and answers with its result as JSON text. The web view library panics,
/// which ends the app, on a result that is no JSON (NaN, dates, circular objects), so the result is read here.
#[cfg(target_os = "macos")]
fn run_script_in(webview: &objc2::runtime::AnyObject, js: &str) -> smol::channel::Receiver<String> {
    let (sender, receiver) = smol::channel::bounded(1);
    let block = block2::RcBlock::new(
        move |result: *mut objc2::runtime::AnyObject,
              _error: *mut objc2::runtime::AnyObject| {
            // SAFETY: WebKit이 넘긴 결과 객체를 메인 스레드에서 읽기만 한다.
            let text = unsafe { result.as_ref() }
                .map(|v| unsafe { js_value_json(v) })
                .unwrap_or_default();
            sender.try_send(text).ok();
        },
    );
    // SAFETY: WKWebView 공개 API를 메인 스레드에서 부른다.
    unsafe {
        let _: () = objc2::msg_send![
            webview,
            evaluateJavaScript: &*objc2_foundation::NSString::from_str(js),
            completionHandler: &*block
        ];
    }
    receiver
}

/// Runs `js` in the top-level document of the script world `name`.
#[cfg(target_os = "macos")]
fn run_in_world(
    webview: &objc2::runtime::AnyObject,
    js: &str,
    name: &'static str,
) -> smol::channel::Receiver<String> {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2_foundation::NSString;
    let (sender, receiver) = smol::channel::bounded(1);
    let fail = |e: &str| serde_json::json!({ "ok": false, "error": e }).to_string();
    let Some(class) = AnyClass::get(c"WKContentWorld") else {
        sender
            .try_send(fail(
                "이 macOS는 따로 떨어진 스크립트 세계를 지원하지 않습니다",
            ))
            .ok();
        return receiver;
    };
    // SAFETY: WKContentWorld·WKWebView 공개 API(macOS 11+)이고 메인 스레드에서 부른다.
    unsafe {
        // 세계를 놓으면 WebKit이 그 세계의 전역(채움·eval 표시)을 버리므로 앱이 끝날 때까지 붙잡아 둔다.
        thread_local! {
            static WORLDS: std::cell::RefCell<Vec<(&'static str, Retained<AnyObject>)>> =
                const { std::cell::RefCell::new(Vec::new()) };
        }
        let world: Retained<AnyObject> = WORLDS.with(|w| {
            let mut worlds = w.borrow_mut();
            if let Some((_, world)) = worlds.iter().find(|(n, _)| *n == name) {
                return world.clone();
            }
            let world: Retained<AnyObject> =
                objc2::msg_send![class, worldWithName: &*NSString::from_str(name)];
            worlds.push((name, world.clone()));
            world
        });
        let block =
            block2::RcBlock::new(move |result: *mut AnyObject, error: *mut AnyObject| {
                let text = match (result.as_ref(), error.as_ref()) {
                    (Some(result), _) => {
                        // 설명이 없는 객체도 있어 Option으로 받는다(없으면 패닉해 앱이 끝난다).
                        let text: Option<Retained<NSString>> =
                            objc2::msg_send![result, description];
                        text.map(|t| t.to_string()).unwrap_or_default()
                    }
                    (None, Some(error)) => {
                        let text: Option<Retained<NSString>> =
                            objc2::msg_send![error, localizedDescription];
                        let text = text.map(|t| t.to_string()).unwrap_or_default();
                        fail(&format!("채우기 스크립트가 실패했습니다: {text}"))
                    }
                    (None, None) => fail("채우기 스크립트가 답하지 않았습니다"),
                };
                sender.try_send(text).ok();
            });
        let frame: Option<&AnyObject> = None;
        let _: () = objc2::msg_send![
            webview,
            evaluateJavaScript: &*NSString::from_str(js),
            inFrame: frame,
            inContentWorld: &*world,
            completionHandler: &*block
        ];
    }
    receiver
}

#[cfg(target_os = "macos")]
fn webview(view: &Entity<WebView>, cx: &App) -> objc2::rc::Retained<wry::WryWebView> {
    use wry::WebViewExtMacOS as _;
    view.read(cx).raw().webview()
}

/// Makes the web view. macOS uses the default store (kept on disk) or the named session's store,
/// and puts back the last run's session cookies before the store's first tab.
#[cfg(target_os = "macos")]
pub(crate) fn build_view(
    configure: impl for<'a> FnOnce(wry::WebViewBuilder<'a>) -> wry::WebViewBuilder<'a>,
    session: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) -> wry::Result<WebView> {
    use wry::{WebViewBuilderExtDarwin as _, WebViewExtMacOS as _};
    let builder = match session {
        Some(name) => {
            // wry quietly uses the default store where named stores are missing, which would
            // mix the accounts, so refuse instead.
            crate::browser_session::supported()
                .and_then(|()| crate::browser_session::check_name(name))
                .map_err(|e| wry::Error::Io(std::io::Error::other(e)))?;
            wry::WebViewBuilder::new()
                .with_data_store_identifier(crate::browser_session::store_id(name))
        }
        None => wry::WebViewBuilder::new(),
    };
    crate::browser_data::restore_session_cookies(session);
    let view = keep_focus(None, || WebView::build(configure(builder), window, cx))?;
    keep_visible_when_covered(&view.raw().webview());
    Ok(view)
}

/// 감싸기 전 `-[NSWindow makeFirstResponder:]` 구현.
#[cfg(target_os = "macos")]
static ORIGINAL_MAKE_FIRST_RESPONDER: std::sync::OnceLock<objc2::runtime::Imp> =
    std::sync::OnceLock::new();

#[cfg(target_os = "macos")]
thread_local! {
    /// cozzle이 키 입력 자리를 되돌리는 동안은 웹뷰에도 넘긴다.
    static ALLOW_FOCUS: Cell<bool> = const { Cell::new(false) };
}

#[cfg(target_os = "macos")]
type MakeFirstResponder = unsafe extern "C-unwind" fn(
    *mut objc2::runtime::AnyObject,
    objc2::runtime::Sel,
    *mut objc2::runtime::AnyObject,
) -> objc2::runtime::Bool;

/// For `COZZLE_TEST_INPUT`: `page` gets the keys, as after a click in the key window.
#[cfg(all(debug_assertions, target_os = "macos"))]
pub fn give_keyboard_in_test(window: &objc2::runtime::AnyObject, page: &objc2::runtime::AnyObject) {
    let _allow = AllowFocus::new();
    // SAFETY: a window and a view in it, on the main thread.
    let _: bool = unsafe { objc2::msg_send![window, makeFirstResponder: page] };
}

/// 살아 있는 동안 웹뷰가 키 입력 자리를 받게 둔다.
#[cfg(target_os = "macos")]
struct AllowFocus(bool);

#[cfg(target_os = "macos")]
impl AllowFocus {
    fn new() -> Self {
        Self(ALLOW_FOCUS.replace(true))
    }
}

#[cfg(target_os = "macos")]
impl Drop for AllowFocus {
    fn drop(&mut self) {
        ALLOW_FOCUS.set(self.0);
    }
}

/// 웹뷰(WKWebView)가 창의 키 입력 자리(first responder)를 가져가는 것을 사용자가 그 페이지를
/// 누를 때만 허락한다. 에이전트의 `browser click`·`fill`이 페이지에서 `focus()`를 부르면 WebKit이
/// 웹뷰를 first responder로 만들어, 숨은 탭이나 옆 칸 페이지가 사용자가 치던 터미널의 키 입력을
/// 가져갔다. 거절하면 지금 자리가 그대로 남는다. 앱 시작 때 한 번 부른다.
#[cfg(target_os = "macos")]
pub fn install_focus_guard() {
    use objc2::runtime::{AnyClass, Imp};
    let Some(window) = AnyClass::get(c"NSWindow") else {
        return;
    };
    let Some(method) = window.instance_method(objc2::sel!(makeFirstResponder:)) else {
        return;
    };
    ORIGINAL_MAKE_FIRST_RESPONDER.get_or_init(|| {
        let ours: MakeFirstResponder = make_first_responder;
        // SAFETY: 원래 메서드와 같은 (self, _cmd, id) -> BOOL 모양이다.
        unsafe { method.set_implementation(std::mem::transmute::<MakeFirstResponder, Imp>(ours)) }
    });
    install_front_guard();
}

#[cfg(target_os = "macos")]
thread_local! {
    /// While `keep_focus` runs in an app that is not in front.
    static STAY_BEHIND: Cell<bool> = const { Cell::new(false) };
}

/// The web view library brings the app to the front for every web view it makes. Doing that and taking it back at once
/// did not always work, and the user's keys went to cozzle. While `STAY_BEHIND` is set the app now ignores it.
#[cfg(target_os = "macos")]
fn install_front_guard() {
    use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
    use objc2::{class, msg_send, sel};
    unsafe extern "C-unwind" fn activate(app: &AnyObject, _: Sel) {
        if !STAY_BEHIND.get() {
            // SAFETY: added only when the superclass has it.
            unsafe { msg_send![super(app, class!(NSApplication)), activate] }
        }
    }
    unsafe extern "C-unwind" fn activate_ignoring(app: &AnyObject, _: Sel, others: Bool) {
        if !STAY_BEHIND.get() {
            // SAFETY: as above.
            unsafe { msg_send![super(app, class!(NSApplication)), activateIgnoringOtherApps: others] }
        }
    }
    let Some(class) = AnyClass::get(c"GPUIApplication") else {
        return;
    };
    let class = class as *const AnyClass as *mut AnyClass;
    // SAFETY: main thread; each function has the shape its type string says. gpui's class has neither method itself.
    unsafe {
        // macOS 14 and later.
        if class!(NSApplication).instance_method(sel!(activate)).is_some() {
            let ours = std::mem::transmute::<unsafe extern "C-unwind" fn(&AnyObject, Sel), Imp>(activate);
            objc2::ffi::class_addMethod(class, sel!(activate), ours, c"v@:".as_ptr());
        }
        let ours = std::mem::transmute::<unsafe extern "C-unwind" fn(&AnyObject, Sel, Bool), Imp>(activate_ignoring);
        objc2::ffi::class_addMethod(class, sel!(activateIgnoringOtherApps:), ours, c"v@:B".as_ptr());
    }
}

#[cfg(target_os = "macos")]
unsafe extern "C-unwind" fn make_first_responder(
    this: *mut objc2::runtime::AnyObject,
    cmd: objc2::runtime::Sel,
    responder: *mut objc2::runtime::AnyObject,
) -> objc2::runtime::Bool {
    // SAFETY: AppKit이 넘긴 창과 응답자는 nil이거나 살아 있는 객체다.
    if let (Some(window), Some(asked)) = unsafe { (this.as_ref(), responder.as_ref()) }
        && !ALLOW_FOCUS.get()
        && let Some(page) = page_of(asked)
        && !user_pressed(window, &page)
    {
        let current: Option<objc2::rc::Retained<objc2::runtime::AnyObject>> =
            unsafe { objc2::msg_send![window, firstResponder] };
        let is_same_page = current.is_some_and(|current| page_of(&current).is_some_and(|holder| *holder == *page));
        if !is_same_page {
            return objc2::runtime::Bool::NO;
        }
    }
    #[cfg(chromium)]
    if responder.is_null() && !ALLOW_FOCUS.get() {
        // SAFETY: AppKit's own window.
        let held: Option<objc2::rc::Retained<objc2::runtime::AnyObject>> =
            unsafe { objc2::msg_send![this, firstResponder] };
        if let Some(held) = held.and_then(|held| held.downcast::<objc2_app_kit::NSView>().ok()) {
            browser_cef::view_lost_keyboard(&held);
        }
    }
    let Some(original) = ORIGINAL_MAKE_FIRST_RESPONDER.get() else {
        return objc2::runtime::Bool::NO;
    };
    // SAFETY: install_focus_guard에서 같은 모양의 원래 구현을 저장했다.
    let original =
        unsafe { std::mem::transmute::<objc2::runtime::Imp, MakeFirstResponder>(*original) };
    unsafe { original(this, cmd, responder) }
}

/// 감싸기 전 `-[GPUIWindow sendEvent:]` 구현.
#[cfg(target_os = "macos")]
static ORIGINAL_SEND_EVENT: std::sync::OnceLock<objc2::runtime::Imp> = std::sync::OnceLock::new();

#[cfg(target_os = "macos")]
thread_local! {
    /// 지금 눌린 마우스 단추를 웹뷰(페이지) 위에서 눌렀는지.
    static PAGE_PRESS: Cell<bool> = const { Cell::new(false) };
    /// Buttons (bit = buttonNumber) pressed on a web view whose release has not come through yet.
    static PAGE_BUTTONS: Cell<u64> = const { Cell::new(0) };
}

#[cfg(target_os = "macos")]
type SendEvent = unsafe extern "C-unwind" fn(
    *mut objc2::runtime::AnyObject,
    objc2::runtime::Sel,
    *mut objc2::runtime::AnyObject,
);

/// 앱 화면에서 시작한 끌기가 웹뷰 위를 지날 때도 앱이 받게 한다. gpui 창의 `sendEvent:`는 포인터 아래가
/// 웹뷰 같은 운영체제 뷰면 끌기 이벤트에 "운영체제 뷰 몫" 표시를 달아 넘기는데, AppKit은 끌기를 누름을
/// 받은 뷰(gpui 뷰)로 보내고 gpui 뷰는 그 표시를 보고 버린다. 그래서 경계·탭을 끌다 브라우저 칸에 들어가면
/// 끌기가 멈췄다. 누름이 웹뷰 밖이었으면 끌기는 그 표시 없이 NSWindow 기본 길로 보낸다. 앱 시작 때 한 번 부른다.
#[cfg(target_os = "macos")]
pub fn install_drag_guard() {
    use objc2::runtime::{AnyClass, Imp};
    let Some(window) = AnyClass::get(c"GPUIWindow") else {
        return;
    };
    let Some(method) = window.instance_method(objc2::sel!(sendEvent:)) else {
        return;
    };
    ORIGINAL_SEND_EVENT.get_or_init(|| {
        let ours: SendEvent = send_event;
        // SAFETY: 원래 메서드와 같은 (self, _cmd, id) -> void 모양이다.
        unsafe { method.set_implementation(std::mem::transmute::<SendEvent, Imp>(ours)) }
    });
    crate::input_method::install();
}

#[cfg(target_os = "macos")]
unsafe extern "C-unwind" fn send_event(
    this: *mut objc2::runtime::AnyObject,
    cmd: objc2::runtime::Sel,
    event: *mut objc2::runtime::AnyObject,
) {
    use objc2::msg_send;
    // NSEventTypeKeyDown.
    const KEY_DOWN: usize = 10;
    // SAFETY: AppKit이 넘긴 창·이벤트는 살아 있는 객체다.
    if let (Some(window), Some(native)) = unsafe { (this.as_ref(), event.as_ref()) } {
        crate::input_method::take_keyboard_for_terminal(native);
        crate::input_method::watch_key(native);
        // 키는 입력기보다 앱이 먼저 볼 것이 있다(⌥+숫자).
        if crate::key_route::send_event(window, native) {
            return;
        }
        let kind: usize = unsafe { msg_send![native, type] };
        if kind == KEY_DOWN {
            // SAFETY: AppKit's own window.
            let responder: Option<objc2::rc::Retained<objc2::runtime::AnyObject>> =
                unsafe { msg_send![window, firstResponder] };
            if let Some(page) = responder.and_then(|responder| page_of(&responder)) {
                crate::browser_popup::note_user(&page);
            }
        }
        let route = drag_route(kind, PAGE_PRESS.get());
        let number = if matches!(route, Route::Press | Route::Release) {
            let number: isize = unsafe { msg_send![native, buttonNumber] };
            number as u32
        } else {
            0
        };
        let button = 1u64.checked_shl(number).unwrap_or(0);
        if is_for_history(&route, number, || pressed_page(window, native).is_some()) {
            crate::press_watch::note_button(if route == Route::Press { "down on a page" } else { "up" }, number);
            give_to_app(window, native, kind);
            return;
        }
        // NSEventTypeSwipe.
        if kind == 31 && pressed_page(window, native).is_some() {
            click_for_swipe(window, native);
            return;
        }
        match route {
            Route::Press => {
                let held: usize = unsafe { msg_send![objc2::class!(NSEvent), pressedMouseButtons] };
                let stale = stale_page_buttons(PAGE_BUTTONS.get(), held as u64, button);
                if stale != 0 {
                    release_page_buttons(window, native, stale);
                }
                let page = pressed_page(window, native);
                let on_page = page.is_some();
                PAGE_PRESS.set(on_page);
                if let Some(page) = page {
                    crate::browser_popup::note_user(&page);
                    // The page gets the focus; the next paint tells when it does not.
                    crate::input_method::forget_terminal();
                }
                let page = PAGE_BUTTONS.get() & !stale;
                PAGE_BUTTONS.set(if on_page { page | button } else { page });
                crate::press_watch::note_button(if on_page { "down on a page" } else { "down" }, number);
                // Also while a button seems held since a press on a page: `held` counts events that programs make too.
                if !on_page {
                    let target = crate::press_watch::before_press(window, native);
                    send_to_window(this, cmd, event);
                    crate::press_watch::after_press(&target, || {
                        release_page_buttons(window, native, GPUI_BUTTONS);
                        give_to_app(window, native, kind);
                    });
                    return;
                }
            }
            Route::Plain => {
                // SAFETY: GPUIWindow는 NSWindow의 하위 클래스다.
                unsafe {
                    let _: () =
                        msg_send![super(window, objc2::class!(NSWindow)), sendEvent: native];
                }
                return;
            }
            Route::Release => {
                PAGE_PRESS.set(false);
                PAGE_BUTTONS.set(PAGE_BUTTONS.get() & !button);
                crate::press_watch::note_button("up", number);
            }
            Route::Original => {}
        }
    }
    send_to_window(this, cmd, event);
}

/// For `COZZLE_TEST_INPUT`: a press on a page whose release was lost in a way that nothing here noticed.
#[cfg(all(debug_assertions, target_os = "macos"))]
pub(crate) fn forget_page_presses() {
    PAGE_BUTTONS.set(0);
}

/// The window's own `sendEvent:`.
#[cfg(target_os = "macos")]
fn send_to_window(
    this: *mut objc2::runtime::AnyObject,
    cmd: objc2::runtime::Sel,
    event: *mut objc2::runtime::AnyObject,
) {
    let Some(original) = ORIGINAL_SEND_EVENT.get() else {
        return;
    };
    // SAFETY: install_drag_guard에서 같은 모양의 원래 구현을 저장했다.
    let original = unsafe { std::mem::transmute::<objc2::runtime::Imp, SendEvent>(*original) };
    unsafe { original(this, cmd, event) }
}

/// The buttons gpui knows: left, right, middle, back and forward.
#[cfg(target_os = "macos")]
const GPUI_BUTTONS: u64 = 0b1_1111;

/// Whether only gpui gets this button event: a side button (AppKit's 3 is back, 4 is forward) pressed on a page, and
/// its release anywhere. `step_with_side_button` takes the press; the web view would step a second time.
// ponytail: pages never see the side buttons. Ask the page first if one has a use for them.
#[cfg(any(target_os = "macos", test))]
fn is_for_history(route: &Route, number: u32, on_page: impl FnOnce() -> bool) -> bool {
    matches!(number, 3 | 4) && (*route == Route::Release || *route == Route::Press && on_page())
}

/// Gives a button event to gpui's own view and not to the one under the pointer. `kind` is its NSEventType.
#[cfg(target_os = "macos")]
fn give_to_app(window: &objc2::runtime::AnyObject, press: &objc2::runtime::AnyObject, kind: usize) {
    use objc2::msg_send;
    let Some(view) = gpui_view(window) else {
        return;
    };
    // SAFETY: main thread; the event AppKit passed to the window, for the methods of its kind.
    unsafe {
        match kind {
            1 => msg_send![&view, mouseDown: press],
            3 => msg_send![&view, rightMouseDown: press],
            26 => msg_send![&view, otherMouseUp: press],
            _ => msg_send![&view, otherMouseDown: press],
        }
    }
}

/// Some mice, or the programs that come with them, send a swipe for a side button. gpui would take it for a press that
/// never ends, so it gets a click of that button instead. As in WebKit, only the event that has the direction counts:
/// the begin of the swipe for some, the end for others.
#[cfg(target_os = "macos")]
fn click_for_swipe(window: &objc2::runtime::AnyObject, swipe: &objc2::runtime::AnyObject) {
    // SAFETY: main thread; a swipe has it.
    let delta: f64 = unsafe { objc2::msg_send![swipe, deltaX] };
    let Some(number) = swiped_button(delta) else { return };
    let Some(click) = side_click(swipe, number) else { return };
    crate::press_watch::note_button("swipe on a page", number);
    for (kind, event) in click {
        give_to_app(window, &event, kind);
    }
}

/// The press and the release of a side button at the place of the event `like`, with their NSEventTypes. Both or none:
/// not every page has a `step_with_side_button` that ends the press, and gpui would count it until its release.
#[cfg(target_os = "macos")]
fn side_click(
    like: &objc2::runtime::AnyObject,
    number: u32,
) -> Option<[(usize, objc2::rc::Retained<objc2::runtime::AnyObject>); 2]> {
    // SAFETY: main thread; an event has it.
    let at: objc2_foundation::NSPoint = unsafe { objc2::msg_send![like, locationInWindow] };
    // NSEventTypeOtherMouseDown·OtherMouseUp.
    let (down, up) = (25, 26);
    Some([(down, button_event(like, down, number, at)?), (up, button_event(like, up, number, at)?)])
}

/// The side button for the `deltaX` of a swipe. None for the event without a direction.
#[cfg(any(target_os = "macos", test))]
fn swiped_button(delta: f64) -> Option<u32> {
    match delta {
        back if back > 0. => Some(3),
        forward if forward < 0. => Some(4),
        _ => None,
    }
}

/// Page presses whose release never came, as seen at a new press of `button`. A web view can swallow
/// a release (its context menu tracks the mouse itself), and gpui then keeps the pointer captured by
/// that web view, so every later click in the app goes to the page. A button pressed again, or no
/// longer held, has lost its release; one still held is a real chord.
#[cfg(any(target_os = "macos", test))]
fn stale_page_buttons(page: u64, held: u64, button: u64) -> u64 {
    page & (button | !held)
}

/// Gives gpui the lost releases so it ends those presses and lets go of the web view. Only the gpui
/// view gets them: the web view swallowed them itself, and a late release there fires a page click.
/// Far outside the window, so no app control gets a click from them either.
#[cfg(target_os = "macos")]
fn release_page_buttons(
    window: &objc2::runtime::AnyObject,
    press: &objc2::runtime::AnyObject,
    stale: u64,
) {
    use objc2::msg_send;
    let Some(view) = gpui_view(window) else {
        return;
    };
    let far = objc2_foundation::NSPoint::new(-100_000., -100_000.);
    for number in (0..64u32).filter(|n| stale & (1 << n) != 0) {
        // NSEventTypeLeftMouseUp·RightMouseUp·OtherMouseUp.
        let kind: usize = match number {
            0 => 2,
            1 => 4,
            _ => 26,
        };
        let Some(up) = button_event(press, kind, number, far) else {
            continue;
        };
        // SAFETY: main thread; a mouse event for that window.
        unsafe {
            match number {
                0 => msg_send![&view, mouseUp: &*up],
                1 => msg_send![&view, rightMouseUp: &*up],
                _ => msg_send![&view, otherMouseUp: &*up],
            }
        }
    }
}

/// A button event for the window of the event `like`. `kind` is its NSEventType, `number` AppKit's number of the button.
#[cfg(target_os = "macos")]
fn button_event(
    like: &objc2::runtime::AnyObject,
    kind: usize,
    number: u32,
    at: objc2_foundation::NSPoint,
) -> Option<objc2::rc::Retained<objc2::runtime::AnyObject>> {
    use objc2::msg_send;
    let none: Option<&objc2::runtime::AnyObject> = None;
    // SAFETY: main thread; the class method gets its documented arguments.
    let event: Option<_> = unsafe {
        let window: isize = msg_send![like, windowNumber];
        let time: f64 = msg_send![like, timestamp];
        msg_send![
            objc2::class!(NSEvent),
            mouseEventWithType: kind,
            location: at,
            modifierFlags: 0usize,
            timestamp: time,
            windowNumber: window,
            context: none,
            eventNumber: 0isize,
            clickCount: 1isize,
            pressure: 0f32
        ]
    };
    with_button(event?, number)
}

/// gpui's own view in the window.
#[cfg(target_os = "macos")]
fn gpui_view(window: &objc2::runtime::AnyObject) -> Option<objc2::rc::Retained<objc2::runtime::AnyObject>> {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    let gpui = AnyClass::get(c"GPUIView")?;
    // SAFETY: main thread; only reads the window's views.
    unsafe {
        let content: Option<Retained<AnyObject>> = msg_send![window, contentView];
        let views: Retained<AnyObject> = msg_send![&content?, subviews];
        let count: usize = msg_send![&views, count];
        (0..count).map(|i| -> Retained<AnyObject> { msg_send![&views, objectAtIndex: i] }).find(|view| {
            let is: Bool = msg_send![view, isKindOfClass: gpui];
            is.as_bool()
        })
    }
}

/// `mouseEventWithType:` always reports button 0; other buttons are set on a Quartz copy.
#[cfg(target_os = "macos")]
pub(crate) fn with_button(
    event: objc2::rc::Retained<objc2::runtime::AnyObject>,
    number: u32,
) -> Option<objc2::rc::Retained<objc2::runtime::AnyObject>> {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    if number == 0 {
        return Some(event);
    }
    unsafe extern "C" {
        fn CGEventSetIntegerValueField(event: *mut AnyObject, field: u32, value: i64);
    }
    // kCGMouseEventButtonNumber
    const BUTTON_NUMBER: u32 = 3;
    // SAFETY: `CGEvent` returns a Quartz copy owned by the event, valid while `event` lives.
    unsafe {
        let quartz: *mut AnyObject = msg_send![&event, CGEvent];
        if quartz.is_null() {
            return None;
        }
        CGEventSetIntegerValueField(quartz, BUTTON_NUMBER, i64::from(number));
        msg_send![objc2::class!(NSEvent), eventWithCGEvent: quartz]
    }
}

#[cfg(any(target_os = "macos", test))]
#[derive(Debug, PartialEq)]
enum Route {
    /// 누름: 어디서 눌렀는지 적고 원래 길로.
    Press,
    /// 앱 화면에서 누른 끌기: NSWindow 기본 길로.
    Plain,
    /// 뗌: 적은 것을 지우고 원래 길로.
    Release,
    Original,
}

/// NSEventType과 누름 자리로 이벤트를 어느 길로 보낼지 고른다.
#[cfg(any(target_os = "macos", test))]
fn drag_route(kind: usize, page_press: bool) -> Route {
    match kind {
        // LeftMouseDown·RightMouseDown·OtherMouseDown.
        1 | 3 | 25 => Route::Press,
        // LeftMouseDragged·RightMouseDragged·OtherMouseDragged.
        6 | 7 | 27 if !page_press => Route::Plain,
        // LeftMouseUp·RightMouseUp·OtherMouseUp.
        2 | 4 | 26 => Route::Release,
        _ => Route::Original,
    }
}

/// 지금 처리 중인 누름이 웹뷰(페이지) 위인지. 웹뷰는 gpui 뒤쪽 히트박스를 모두 막아(BlockMouse) 그 자리 누름에는
/// 칸 같은 바깥 요소의 누름 처리가 돌지 않는다. 그런 곳은 이것으로 페이지 누름을 따로 받는다.
#[cfg(target_os = "macos")]
pub fn pressing_page() -> bool {
    PAGE_PRESS.get()
}

#[cfg(not(target_os = "macos"))]
pub fn pressing_page() -> bool {
    false
}

/// The web view that is on top where the press is.
#[cfg(target_os = "macos")]
fn pressed_page(
    window: &objc2::runtime::AnyObject,
    event: &objc2::runtime::AnyObject,
) -> Option<objc2::rc::Retained<objc2_app_kit::NSView>> {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    use objc2_foundation::NSPoint;
    // SAFETY: 메인 스레드에서 AppKit 뷰 계층을 읽기만 한다.
    unsafe {
        let content: Option<objc2::rc::Retained<AnyObject>> = msg_send![window, contentView];
        let content = content?;
        let at: NSPoint = msg_send![event, locationInWindow];
        let none: Option<&AnyObject> = None;
        let parent: Option<objc2::rc::Retained<AnyObject>> = msg_send![&content, superview];
        let local: NSPoint = match &parent {
            Some(p) => msg_send![p, convertPoint: at, fromView: none],
            None => at,
        };
        let hit: Option<objc2::rc::Retained<AnyObject>> = msg_send![&content, hitTest: local];
        hit.and_then(|hit| page_of(&hit))
    }
}

/// 응답자가 웹뷰거나 웹뷰 안의 뷰면 그 웹뷰.
#[cfg(target_os = "macos")]
fn page_of(
    responder: &objc2::runtime::AnyObject,
) -> Option<objc2::rc::Retained<objc2_app_kit::NSView>> {
    use objc2::Message as _;
    use objc2_foundation::NSObjectProtocol as _;
    // The Chromium engine's class exists only once it is loaded.
    let pages = [c"WKWebView", c"CefBrowserHostView"].map(objc2::runtime::AnyClass::get);
    let mut view = responder.downcast_ref::<objc2_app_kit::NSView>()?.retain();
    loop {
        if pages.iter().flatten().any(|page| view.isKindOfClass(page)) {
            return Some(view);
        }
        // SAFETY: 메인 스레드에서 AppKit 뷰 계층을 읽기만 한다.
        view = unsafe { view.superview() }?;
    }
}

/// Puts a hidden tab's web view fully left of the window. It keeps its size, so the page layout
/// does not change, unless a device size asks for another. It is not hidden, so keyboard focus
/// goes back to the app here; off the window, the pointer cannot reach it.
#[cfg(target_os = "macos")]
fn park(
    view: &WebView,
    page: &objc2_app_kit::NSView,
    area: (f32, f32),
    device: Option<(f64, f64)>,
) -> wry::Result<()> {
    view.raw().focus_parent()?;
    let frame = page.frame().size;
    let content = page
        .window()
        .and_then(|w| w.contentView())
        .map(|v| v.frame().size);
    let (width, height) = park_size(
        device,
        (frame.width, frame.height),
        (f64::from(area.0), f64::from(area.1)),
        content.map(|c| (c.width, c.height)),
    );
    view.set_bounds(parked_bounds(width, height))
}

/// Left of the window, where nobody sees or clicks the page.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn parked_bounds(width: f64, height: f64) -> wry::Rect {
    wry::Rect {
        position: wry::dpi::LogicalPosition::new(-(width + PARK_GAP), 0.).into(),
        size: wry::dpi::LogicalSize::new(width, height).into(),
    }
}

/// The size a parked page keeps: its device size first, since nothing draws a hidden tab to give
/// it one. A tab that was never drawn has a 0×0 web view, where a snapshot is empty and every
/// element "is not visible", so it borrows the last page area, else the window's content size,
/// else a common desktop size.
#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn park_size(
    device: Option<(f64, f64)>,
    frame: (f64, f64),
    area: (f64, f64),
    content: Option<(f64, f64)>,
) -> (f64, f64) {
    let usable = |(w, h): (f64, f64)| w >= 1. && h >= 1.;
    [device, Some(frame), Some(area), content]
        .into_iter()
        .flatten()
        .find(|s| usable(*s))
        .unwrap_or((1280., 800.))
}

/// Tells the page runtime whether its tab is in view (`window.__cozzle.shown`).
fn drawings_shown_script(shown: bool) -> String {
    format!("window.__cozzle && window.__cozzle.shown({shown})")
}

/// Between a parked web view and the left edge of the window, so that no shadow or border reaches into it.
#[cfg(any(target_os = "macos", target_os = "windows"))]
const PARK_GAP: f64 = 64.;

/// 웹뷰가 창에서 보이지 않는지: 숨었거나 창 밖에 치워졌다(`park`).
#[cfg(target_os = "macos")]
pub fn out_of_view(page: &objc2_app_kit::NSView) -> bool {
    if page.isHiddenOrHasHiddenAncestor() {
        return true;
    }
    let Some(content) = page.window().and_then(|w| w.contentView()) else {
        return true;
    };
    let frame = page.convertRect_toView(page.bounds(), Some(&content));
    !rects_meet(frame, content.bounds())
}

/// 두 사각형이 넓이 있게 겹치는지.
#[cfg(target_os = "macos")]
fn rects_meet(a: objc2_foundation::NSRect, b: objc2_foundation::NSRect) -> bool {
    let (ax, ay) = (a.origin.x + a.size.width, a.origin.y + a.size.height);
    let (bx, by) = (b.origin.x + b.size.width, b.origin.y + b.size.height);
    a.origin.x < bx && b.origin.x < ax && a.origin.y < by && b.origin.y < ay
}

/// Whether the input being handled is a press of the user on that page. A pop-up lies inside its opener's
/// rectangle, so the page must be on top there: else the opener could take the keys typed after a click in the
/// pop-up.
#[cfg(target_os = "macos")]
fn user_pressed(window: &objc2::runtime::AnyObject, page: &objc2_app_kit::NSView) -> bool {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    use objc2_foundation::NSPoint;
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return false;
    };
    let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
    let event: Option<objc2::rc::Retained<AnyObject>> = unsafe { msg_send![&app, currentEvent] };
    let Some(event) = event else {
        return false;
    };
    // NSEventTypeLeftMouseDown·RightMouseDown·OtherMouseDown.
    let kind: usize = unsafe { msg_send![&event, type] };
    let event_window: *mut AnyObject = unsafe { msg_send![&event, window] };
    if !matches!(kind, 1 | 3 | 25) || !std::ptr::eq(event_window, window) {
        return false;
    }
    let at: NSPoint = unsafe { msg_send![&event, locationInWindow] };
    !out_of_view(page) && is_on_top(window, page, at)
}

/// Whether a page, not the app, gets the keys of the window `app_view` is in.
#[cfg(target_os = "macos")]
pub fn page_has_keyboard(app_view: &objc2_app_kit::NSView) -> bool {
    let responder = app_view.window().and_then(|window| window.firstResponder());
    responder.is_some_and(|responder| page_of(&responder).is_some())
}

/// gpui's own view in the window. None in tests, whose windows have none.
#[cfg(target_os = "macos")]
pub fn app_view(window: &Window) -> Option<objc2::rc::Retained<objc2_app_kit::NSView>> {
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if cfg!(test) {
        return None;
    }
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // SAFETY: gpui's own NSView, alive while the window is; retained here.
    unsafe { objc2::rc::Retained::retain(handle.ns_view.as_ptr().cast()) }
}

/// 웹뷰를 만들거나 숨기는 동안 바뀐 키 입력 자리를 되돌리고, 앱이 앞으로 나오지 않게 한다(`install_front_guard`).
/// WKWebView가 창의 first responder를 가져갈 수 있다. 뒤에서 여는 탭이 사용자가 치던 곳(다른 앱 포함)을
/// 빼앗지 않게 그 전 상태로 돌린다. 키 입력이 `page` 안에 있었으면 그 페이지가 숨으며 내놓는 것이라 되돌리지
/// 않는다.
#[cfg(target_os = "macos")]
fn keep_focus<T>(page: Option<&objc2_app_kit::NSView>, make: impl FnOnce() -> T) -> T {
    use objc2_app_kit::NSApplication;
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return make();
    };
    let app = NSApplication::sharedApplication(mtm);
    let active = app.isActive();
    let before: Vec<_> = app
        .windows()
        .iter()
        .map(|w| {
            let responder = w.firstResponder();
            (w, responder)
        })
        .collect();
    let was_behind = STAY_BEHIND.replace(!active);
    let made = make();
    STAY_BEHIND.set(was_behind);
    let _allow = AllowFocus::new();
    let inside = |responder: &objc2_app_kit::NSResponder| {
        page.is_some_and(|page| {
            responder
                .downcast_ref::<objc2_app_kit::NSView>()
                .is_some_and(|view| view.isDescendantOf(page))
        })
    };
    for (window, responder) in before {
        if responder.as_deref().is_some_and(inside) {
            continue;
        }
        let now = window.firstResponder();
        let same = now.as_ref().map(objc2::rc::Retained::as_ptr)
            == responder.as_ref().map(objc2::rc::Retained::as_ptr);
        if !same {
            window.makeFirstResponder(responder.as_deref());
        }
    }
    if !active {
        app.deactivate();
    }
    made
}

/// Call when the web view of a tab goes, so that another page with the keyboard keeps it. The web view library hands the
/// keyboard to the app when it drops the view. A moment later it takes the layer out of the window, which mounts every
/// other page again, and AppKit then leaves the keyboard to nobody.
#[cfg(target_os = "macos")]
fn keep_keyboard_of_others(cx: &mut App) {
    use objc2_app_kit::{NSApplication, NSView};
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return;
    };
    let windows = NSApplication::sharedApplication(mtm).windows();
    let holders = windows.iter().filter_map(|window| {
        let holder = window.firstResponder()?.downcast::<NSView>().ok()?;
        page_of(&holder).map(|_| (window, holder))
    });
    let holders: Vec<_> = holders.collect();
    if holders.is_empty() {
        return;
    }
    let give_back = move |may_take_from_app: bool| {
        if crate::input_method::focused_terminal().is_some() {
            return;
        }
        let _allow = AllowFocus::new();
        for (window, holder) in &holders {
            let now = window.firstResponder().and_then(|now| now.downcast::<NSView>().ok());
            let is_lost = now.is_none_or(|now| may_take_from_app && page_of(&now).is_none());
            if is_lost && holder.window().is_some_and(|its| its == *window) && !out_of_view(holder) {
                window.makeFirstResponder(Some(holder));
            }
        }
    };
    cx.defer(move |cx| {
        give_back(true);
        // The library's own task was asked for before this one. The user can act in between.
        cx.spawn(async move |_| give_back(false)).detach();
    });
}

/// WebKit은 창이 다른 창에 가려지거나 화면 밖에 있으면 페이지를 숨은 것으로 보고 rAF·CSS 전환을 멈춘다.
/// 에이전트는 사용자가 다른 창을 보는 동안에도 브라우저를 다루므로, 보이는 탭은 창이 가려져도 보이는 페이지로 둔다.
/// 탭을 숨길 때는 gpui-cn이 웹뷰를 감추므로(`set_visible`) 숨은 탭은 그대로 hidden이다.
#[cfg(target_os = "macos")]
fn keep_visible_when_covered(webview: &objc2::runtime::AnyObject) {
    use objc2::runtime::Bool;
    // 공개되지 않은 WebKit 설정이라 있는지 먼저 본다. 없으면 예전처럼 둔다.
    // SAFETY: WKWebView를 메인 스레드에서 다루고, 고르기 전에 응답하는지 확인한다.
    unsafe {
        let set = objc2::sel!(_setWindowOcclusionDetectionEnabled:);
        let known: Bool = objc2::msg_send![webview, respondsToSelector: set];
        if known.as_bool() {
            let _: () = objc2::msg_send![webview, _setWindowOcclusionDetectionEnabled: Bool::NO];
        }
    }
}

/// What `watch_page` hooked up, for the tab of the page.
#[cfg(target_os = "windows")]
struct Watched {
    contexts: Rc<std::cell::RefCell<crate::browser_devtools::Contexts>>,
    loads: Rc<std::cell::RefCell<loads::Loads>>,
    registered: crate::browser_popup::Registered,
    keyboard: Rc<crate::browser_popup::Keyboard>,
}

/// Hooks up what wry does not offer: page processes that end, loads, cozzle's script worlds, dialogs and new windows.
/// A tab where WebView2 refuses one of them works without it, and the log says so.
#[cfg(target_os = "windows")]
fn watch_page(view: &WebView, session: Option<&str>, links: &Links) -> (world::Worlds, Watched) {
    use windows::core::{Interface as _, PWSTR};
    use wry::WebViewExtWindows as _;
    let (world_notices, ended) = (links.notices.clone(), links.notices.clone());
    let worlds = install_windows_hooks(view, session, &private_script(WORLD_POST), move |notice| {
        world_notices.try_send(notice).ok();
    });
    let watched = on_page_end_windows(view, move || {
        ended.try_send(Notice::PageEnded).ok();
    });
    if let Err(error) = watched {
        eprintln!("cozzle: this tab will not reload by itself if its page process ends: {error}");
    }
    let loads = Rc::new(std::cell::RefCell::new(loads::Loads::default()));
    if let Err(error) = watch_loads(view, &loads, &links.page) {
        eprintln!("cozzle: browser commands cannot tell when a page of this tab has loaded: {error}");
    }

    let webview = view.raw().webview();
    // WebView2 lets go of its handlers, and so of the page, when the web view closes.
    let (shown, marked, moving) = (webview.clone(), webview.clone(), loads.clone());
    let contexts = worlds.contexts.clone();
    let known = contexts.clone();
    links.page.attach(linked_pages::Engine {
        address: Box::new(move || {
            let mut url = PWSTR::null();
            // SAFETY: WebView2 public API on the UI thread; the string is taken and freed once.
            unsafe { shown.Source(&mut url) }.map(|()| webview2_com::take_pwstr(url)).unwrap_or_default()
        }),
        is_moving: Box::new(move || moving.borrow().moving(Instant::now())),
        mark_agent: Box::new(move |script| {
            drop(crate::browser_devtools::eval_in_page(&marked, &agent_mark_script(script), false));
            drop(world::eval_in_world(&marked, &known, AGENT_ACTED_SCRIPT, world::LOGIN_WORLD));
        }),
    });
    let key = webview.as_raw() as usize;
    // The tab closes the web view itself (`Browser::end_linked_page`).
    let registered = crate::browser_popup::Registered::new(key, links.page.clone(), |_| false);

    let (page, external, session) = (links.page.clone(), links.external_links.clone(), session.map(str::to_owned));
    let (popups, closed, lost) = (links.notices.clone(), links.notices.clone(), links.notices.clone());
    let close = move || {
        crate::browser_popup::note_closed(key);
        closed.try_send(Notice::Closed).ok();
    };
    let callbacks = crate::browser_popup::Callbacks {
        open: Box::new(move |asked| {
            open_window(&page, asked, external.load(Ordering::Relaxed), session.clone(), &popups);
        }),
        closed: links.page.is_child().then(|| Box::new(close) as Box<dyn Fn()>),
        lost_keyboard: Rc::new(move || {
            lost.try_send(Notice::KeyboardLost).ok();
        }),
    };
    let raw = view.raw();
    let keyboard = crate::browser_popup::attach(&webview, &raw.controller(), &raw.environment(), callbacks);
    let keyboard = keyboard.unwrap_or_else(|error| {
        eprintln!("cozzle: a page of this tab cannot open new windows: {error}");
        Rc::default()
    });
    (worlds, Watched { contexts, loads, registered, keyboard })
}

/// Calls `ended` when the page's render process exits; WebView2 then shows its own error page.
#[cfg(target_os = "windows")]
fn on_page_end_windows(view: &WebView, ended: impl Fn() + 'static) -> windows::core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
        ICoreWebView2ProcessFailedEventArgs,
    };
    use wry::WebViewExtWindows as _;
    let handler = webview2_com::ProcessFailedEventHandler::create(Box::new(
        move |_, args: Option<ICoreWebView2ProcessFailedEventArgs>| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            // SAFETY: WebView2 event args, read on the UI thread during the event.
            unsafe { args.ProcessFailedKind(&mut kind)? };
            // Other kinds are iframes, helper processes or the whole browser process, which a
            // reload of this page does not bring back.
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                ended();
            }
            Ok(())
        },
    ));
    let mut token = 0i64;
    // SAFETY: WebView2 public API on the UI thread. The web view keeps the handler alive.
    unsafe { view.raw().webview().add_ProcessFailed(&handler, &mut token) }
}

/// Passes WebView2's main frame load events to `loads`, and moves through the history to `page`.
#[cfg(target_os = "windows")]
fn watch_loads(
    view: &WebView,
    loads: &Rc<std::cell::RefCell<loads::Loads>>,
    page: &Rc<Page>,
) -> windows::core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_NAVIGATION_KIND, COREWEBVIEW2_NAVIGATION_KIND_BACK_OR_FORWARD, COREWEBVIEW2_WEB_ERROR_STATUS,
        ICoreWebView2, ICoreWebView2ContentLoadingEventArgs, ICoreWebView2NavigationCompletedEventArgs,
        ICoreWebView2NavigationCompletedEventArgs2, ICoreWebView2NavigationStartingEventArgs,
        ICoreWebView2NavigationStartingEventArgs3, ICoreWebView2SourceChangedEventArgs,
    };
    use windows::core::{BOOL, Interface as _, PWSTR};
    use wry::WebViewExtWindows as _;
    let webview = view.raw().webview();
    let mut token = 0i64;

    let (state, page) = (loads.clone(), page.clone());
    let starting = webview2_com::NavigationStartingEventHandler::create(Box::new(
        move |_, args: Option<ICoreWebView2NavigationStartingEventArgs>| {
            let Some(args) = args else { return Ok(()) };
            let (mut id, mut uri, mut blocked) = (0u64, PWSTR::null(), BOOL::default());
            // SAFETY: WebView2 event args, read on the UI thread during the event.
            let uri = unsafe {
                args.NavigationId(&mut id)?;
                args.Uri(&mut uri)?;
                args.Cancel(&mut blocked)?;
                webview2_com::take_pwstr(uri)
            };
            let mut loads = state.borrow_mut();
            loads.started(id, &uri);
            // cozzle's own navigation handler ran before this one.
            if blocked.as_bool() {
                loads.ended(id, loads::End::Failed("cozzle blocked this address".into()), Instant::now());
                return Ok(());
            }
            let mut kind = COREWEBVIEW2_NAVIGATION_KIND::default();
            let kind_known = args
                .cast::<ICoreWebView2NavigationStartingEventArgs3>()
                // SAFETY: as above.
                .and_then(|args| unsafe { args.NavigationKind(&mut kind) });
            // An older runtime does not tell, so it can be the history.
            if kind_known.is_err() || kind == COREWEBVIEW2_NAVIGATION_KIND_BACK_OR_FORWARD {
                page.allow_move(true);
            }
            Ok(())
        },
    ));
    // SAFETY: WebView2 public API on the UI thread. The web view keeps the handlers alive.
    unsafe { webview.add_NavigationStarting(&starting, &mut token)? };

    let state = loads.clone();
    let content = webview2_com::ContentLoadingEventHandler::create(Box::new(
        move |_, args: Option<ICoreWebView2ContentLoadingEventArgs>| {
            let Some(args) = args else { return Ok(()) };
            let mut id = 0u64;
            // SAFETY: as above.
            unsafe { args.NavigationId(&mut id)? };
            state.borrow_mut().shown(id);
            Ok(())
        },
    ));
    // SAFETY: as above.
    unsafe { webview.add_ContentLoading(&content, &mut token)? };

    let state = loads.clone();
    let source = webview2_com::SourceChangedEventHandler::create(Box::new(
        move |webview: Option<ICoreWebView2>, args: Option<ICoreWebView2SourceChangedEventArgs>| {
            let (Some(webview), Some(args)) = (webview, args) else { return Ok(()) };
            let (mut new_document, mut uri) = (BOOL::default(), PWSTR::null());
            // SAFETY: as above.
            let uri = unsafe {
                args.IsNewDocument(&mut new_document)?;
                webview.Source(&mut uri)?;
                webview2_com::take_pwstr(uri)
            };
            if !new_document.as_bool() {
                state.borrow_mut().moved_in_document(&uri);
            }
            Ok(())
        },
    ));
    // SAFETY: as above.
    unsafe { webview.add_SourceChanged(&source, &mut token)? };

    let state = loads.clone();
    let completed = webview2_com::NavigationCompletedEventHandler::create(Box::new(
        move |_, args: Option<ICoreWebView2NavigationCompletedEventArgs>| {
            let Some(args) = args else { return Ok(()) };
            let (mut id, mut success, mut http) = (0u64, BOOL::default(), 0i32);
            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
            // SAFETY: as above.
            unsafe {
                args.NavigationId(&mut id)?;
                args.IsSuccess(&mut success)?;
                args.WebErrorStatus(&mut status)?;
                // Older runtimes do not tell the HTTP status.
                if let Ok(args) = args.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
                    args.HttpStatusCode(&mut http).ok();
                }
            }
            let end = loads::webview2_end(success.as_bool(), status.0, http);
            state.borrow_mut().ended(id, end, Instant::now());
            Ok(())
        },
    ));
    // SAFETY: as above.
    unsafe { webview.add_NavigationCompleted(&completed, &mut token) }
}

/// What `watch_page` hooked up, for the tab of the page.
#[cfg(target_os = "linux")]
struct Watched {
    loads: Rc<std::cell::RefCell<loads::Loads>>,
    registered: crate::browser_popup::Registered,
}

/// Hooks up what wry does not offer: page processes that end, cozzle's script worlds, dialogs, loads and new windows.
/// `maker` makes the pages of those windows; its channel is that of the page that opened this one.
#[cfg(target_os = "linux")]
fn watch_page(view: &WebView, links: &Links, mut maker: PageMaker) -> Watched {
    use webkit2gtk::{SettingsExt as _, WebViewExt as _};
    use wry::WebViewExtUnix as _;
    let webview = view.raw().webview();
    let (ended, world_notices) = (links.notices.clone(), links.notices.clone());
    webview.connect_web_process_terminated(move |_, _| {
        ended.try_send(Notice::PageEnded).ok();
    });
    let deliver = move |m: world::Message| {
        if let Some(notice) = world_notice(m.private, m.login, m.body, &m.frame_url, m.main) {
            world_notices.try_send(notice).ok();
        }
    };
    let (js, login_js) = (private_script(WORLD_POST), include_str!("login_capture.js"));
    maker.channel = world::install(&webview, maker.channel.as_ref(), &js, login_js, deliver);
    if maker.channel.is_none() {
        eprintln!("cozzle: WebKitGTK refused the script world; shortcuts and sign-in capture are off in this tab");
    }
    crate::js_dialogs::attach(&webview);
    let loads = Rc::new(std::cell::RefCell::new(loads::Loads::default()));
    watch_loads(view, &loads);
    // After `loads` heard of a new document, because the page asks for its address then.
    watch_moves(&webview, links);
    links.page.attach(page_engine(&webview, &loads));
    // As on macOS. Else a sign-in that asks its server before it opens its window gets none. `admit_window` has the
    // limits.
    if let Some(settings) = webview.settings() {
        settings.set_javascript_can_open_windows_automatically(true);
    }

    let (page, external) = (links.page.clone(), links.external_links.clone());
    let (popups, closed) = (links.notices.clone(), links.notices.clone());
    let close = move || {
        closed.try_send(Notice::Closed).ok();
    };
    let callbacks = crate::browser_popup::Callbacks {
        open: Box::new(move |asked| open_window(&page, asked, &maker, external.load(Ordering::Relaxed), &popups)),
        closed: links.page.is_child().then(|| Box::new(close) as Box<dyn Fn()>),
    };
    let registered = crate::browser_popup::register(&webview, links.page.clone(), callbacks);
    Watched { loads, registered }
}

/// Asks cozzle about every move of the page and tells it about new documents. wry can do both, but it does not say
/// that a move goes through the history.
#[cfg(target_os = "linux")]
fn watch_moves(webview: &webkit2gtk::WebView, links: &Links) {
    use webkit2gtk::glib::object::Cast as _;
    use webkit2gtk::{
        LoadEvent, NavigationPolicyDecision, NavigationPolicyDecisionExt as _, NavigationType, PolicyDecisionExt as _,
        PolicyDecisionType, URIRequestExt as _, WebViewExt as _,
    };
    let decide = links.decides();
    webview.connect_decide_policy(move |_, decision, kind| {
        if kind != PolicyDecisionType::NavigationAction {
            return false;
        }
        let action = decision.downcast_ref::<NavigationPolicyDecision>().and_then(|decision| decision.navigation_action());
        let Some(action) = action else { return false };
        let Some(url) = action.request().and_then(|request| request.uri()) else { return false };
        let is_history = action.navigation_type() == NavigationType::BackForward;
        if decide(&url, &Frame { is_history, ..Default::default() }) {
            decision.use_();
        } else {
            decision.ignore();
        }
        true
    });
    let loaded = links.loaded();
    webview.connect_load_changed(move |webview, event| {
        let event = match event {
            LoadEvent::Committed => wry::PageLoadEvent::Started,
            LoadEvent::Finished => wry::PageLoadEvent::Finished,
            _ => return,
        };
        loaded(event, &webview.uri().unwrap_or_default());
    });
}

/// What WebKitGTK does for the rules between linked pages.
#[cfg(target_os = "linux")]
fn page_engine(webview: &webkit2gtk::WebView, loads: &Rc<std::cell::RefCell<loads::Loads>>) -> linked_pages::Engine {
    use webkit2gtk::WebViewExt as _;
    use webkit2gtk::glib::object::ObjectExt as _;
    const BLANK: &str = "about:blank";
    let is_opening = {
        let loads = loads.clone();
        move |webview: &webkit2gtk::WebView| loads.borrow().is_opening(webview.is_loading())
    };
    let is_moving = is_opening.clone();
    let (shown, moving, marked) = (webview.downgrade(), webview.downgrade(), webview.downgrade());
    // Of the document that shows. The web view's own address can be that of the next one already.
    let address = std::cell::RefCell::new(BLANK.to_owned());
    linked_pages::Engine {
        address: Box::new(move || {
            if let Some(webview) = shown.upgrade().filter(|webview| !is_opening(webview)) {
                let url = webview.uri().filter(|url| !url.is_empty());
                address.replace(url.map_or_else(|| BLANK.to_owned(), String::from));
            }
            address.borrow().clone()
        }),
        is_moving: Box::new(move || moving.upgrade().is_some_and(|webview| is_moving(&webview))),
        mark_agent: Box::new(move |script| {
            if let Some(webview) = marked.upgrade() {
                let none = None::<&webkit2gtk::gio::Cancellable>;
                webview.evaluate_javascript(&agent_mark_script(script), None, None, none, |_| ());
                drop(world::eval_in_world(&webview, AGENT_ACTED_SCRIPT, world::LOGIN_WORLD));
            }
        }),
    }
}

/// Passes WebKitGTK's main frame load events to `loads`. It runs one load at a time, so they all
/// have the same number.
#[cfg(target_os = "linux")]
fn watch_loads(view: &WebView, loads: &Rc<std::cell::RefCell<loads::Loads>>) {
    use webkit2gtk::{LoadEvent, NetworkError, WebViewExt as _};
    use wry::WebViewExtUnix as _;
    const ONLY: u64 = 0;
    let webview = view.raw().webview();
    let state = loads.clone();
    webview.connect_load_changed(move |webview, event| {
        let mut loads = state.borrow_mut();
        match event {
            LoadEvent::Started => loads.started(ONLY, &webview.uri().unwrap_or_default()),
            LoadEvent::Committed => loads.shown(ONLY),
            LoadEvent::Finished => loads.ended(ONLY, loads::End::Done, Instant::now()),
            _ => {}
        }
    });
    let state = loads.clone();
    webview.connect_load_failed(move |_, _, url, error| {
        let end = if error.matches(NetworkError::Cancelled) {
            loads::End::Cancelled
        } else {
            loads::End::Failed(error.message().to_owned())
        };
        let mut loads = state.borrow_mut();
        // A load can fail before it starts; a started one keeps its own request.
        loads.started(ONLY, url);
        loads.ended(ONLY, end, Instant::now());
        // Leaves the error page to WebKitGTK.
        false
    });
}

#[cfg(target_os = "windows")]
fn install_windows_hooks(
    view: &WebView,
    session: Option<&str>,
    private_js: &str,
    deliver: impl Fn(Notice) + 'static,
) -> world::Worlds {
    use windows::core::Interface as _;
    use wry::WebViewExtWindows as _;
    let webview = view.raw().webview();
    let login_js = include_str!("login_capture.js");
    let worlds = world::install(&webview, private_js, login_js, move |m| {
        if let Some(notice) = world_notice(m.private, m.login, m.body, &m.frame_url, m.main) {
            deliver(notice);
        }
    });
    if !worlds.is_complete {
        eprintln!("cozzle: WebView2 refused the script world; shortcuts and sign-in capture are off in this tab");
    }
    crate::extensions::attach(session, &webview);
    let key = webview.as_raw() as usize;
    let dialogs = crate::js_dialogs_win::install(&webview, &view.raw().controller(), move |d| {
        let origin = crate::js_dialogs::uri_origin(&d.uri);
        crate::js_dialogs::present(key, d.kind, origin, d.message, d.default_text, d.visible, d.answer);
    });
    if let Err(error) = dialogs {
        eprintln!("cozzle: page dialogs stay with WebView2 in this tab: {error}");
    }
    worlds
}

/// Writes a screenshot from the DevTools protocol (base64 PNG) to the shot folder and passes on its
/// path.
#[cfg(any(target_os = "windows", chromium))]
fn save_shot(
    shot: smol::channel::Receiver<Result<String, String>>,
    done: impl FnOnce(Result<std::path::PathBuf, String>) + 'static,
    cx: &App,
) {
    cx.spawn(async move |_| {
        let png = match shot.recv().await {
            Ok(Ok(data)) => base64_decode(&data).ok_or_else(|| "the browser engine sent a broken PNG".to_owned()),
            Ok(Err(error)) => Err(error),
            Err(_) => Err("the browser engine did not take the screenshot".to_owned()),
        };
        done(png.and_then(|png| crate::page_shot::write(&png)));
    })
    .detach();
}

// One web context per store (None: the default one), kept for the tabs opened later.
#[cfg(not(target_os = "macos"))]
thread_local! {
    static CONTEXTS: std::cell::RefCell<Vec<(Option<String>, wry::WebContext)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Forgets the web context of a deleted session, so its next tab starts from the emptied folder
/// instead of the cookies the old context still holds in memory.
#[cfg(not(target_os = "macos"))]
pub fn forget_web_context(session: &str) {
    CONTEXTS.with_borrow_mut(|contexts| crate::browser_session::drop_context(contexts, session));
    crate::session_cookies::forget(session);
    #[cfg(target_os = "windows")]
    crate::extensions::forget(session);
}

/// Ends the wait for a WebView2 that never answers, which would freeze the app: wry waits in a message
/// loop that gives up on WM_QUIT.
#[cfg(target_os = "windows")]
struct BoundedWait {
    timer: usize,
}

#[cfg(target_os = "windows")]
thread_local! {
    /// The timer of the wait that goes on, 0 without one.
    static TIMER: Cell<usize> = const { Cell::new(0) };
    static WAIT_IS_OVER: Cell<bool> = const { Cell::new(false) };
}

#[cfg(target_os = "windows")]
impl BoundedWait {
    /// Another process's browser holds the data folder: with other options WebView2 never answers.
    const HELD_FOLDER_MS: u32 = 20_000;
    /// The folder is free, so nothing should hang; the first start on a cold machine can still take
    /// well over 20 s. Only a WebView2 that is broken in some other way reaches this.
    const FREE_FOLDER_MS: u32 = 120_000;

    fn start(folder: Option<&std::path::Path>) -> Self {
        use windows::Win32::UI::WindowsAndMessaging::SetTimer;
        WAIT_IS_OVER.set(false);
        // SAFETY: a timer of this thread without a window; the callback is a plain function.
        let limit = if browser_holds(folder) { Self::HELD_FOLDER_MS } else { Self::FREE_FOLDER_MS };
        let timer = unsafe { SetTimer(None, 0, limit, Some(Self::end)) };
        TIMER.set(timer);
        Self { timer }
    }

    fn is_over(&self) -> bool {
        WAIT_IS_OVER.get()
    }

    /// Runs inside the message loop that waits, so the quit message reaches that loop.
    unsafe extern "system" fn end(_: windows::Win32::Foundation::HWND, _: u32, timer: usize, _: u32) {
        // `KillTimer` leaves a message that is already queued, which the app's own loop or the next wait
        // then gets.
        if TIMER.get() != timer {
            return;
        }
        WAIT_IS_OVER.set(true);
        // SAFETY: posts to this thread's own queue.
        unsafe { windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0) };
    }
}

#[cfg(target_os = "windows")]
impl Drop for BoundedWait {
    fn drop(&mut self) {
        use windows::Win32::UI::WindowsAndMessaging::{KillTimer, MSG, PM_REMOVE, PeekMessageW, WM_QUIT};
        TIMER.set(0);
        // SAFETY: this thread's own timer and queue. WebView2 may have answered just as the time was over;
        // a quit message left behind would end the app.
        unsafe {
            let _ = KillTimer(None, self.timer);
            if self.is_over() {
                let _ = PeekMessageW(&mut MSG::default(), None, WM_QUIT, WM_QUIT, PM_REMOVE);
            }
        }
    }
}

/// Whether a running WebView2 browser holds the data `folder`. Chromium keeps `EBWebView\lockfile`
/// open and lets nobody else write it; the file is gone once that browser ends.
#[cfg(target_os = "windows")]
fn browser_holds(folder: Option<&std::path::Path>) -> bool {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    folder.is_some_and(|folder| {
        std::fs::OpenOptions::new()
            .write(true)
            .open(folder.join("EBWebView").join("lockfile"))
            .is_err_and(|e| e.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
    })
}

/// Runs `build`, which makes a web view on the data `folder`, and gives up when WebView2 does not answer.
#[cfg(not(target_os = "macos"))]
pub(crate) fn bounded(
    folder: Option<&std::path::Path>,
    build: impl FnOnce() -> wry::Result<WebView>,
) -> wry::Result<WebView> {
    #[cfg(target_os = "windows")]
    let wait = BoundedWait::start(folder);
    #[cfg(not(target_os = "windows"))]
    let _ = folder;
    let view = build();
    #[cfg(target_os = "windows")]
    if wait.is_over() && view.is_err() {
        return Err(wry::Error::Io(std::io::Error::other(tr("browser.error.no_answer"))));
    }
    view
}

/// Makes the web view. Without a data folder Windows and Linux keep data next to the executable
/// or keep no cookies, so default tabs share the cozzle data folder and each named session gets
/// its own folder.
#[cfg(not(target_os = "macos"))]
pub(crate) fn build_view(
    configure: impl for<'a> FnOnce(wry::WebViewBuilder<'a>) -> wry::WebViewBuilder<'a>,
    session: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) -> wry::Result<WebView> {
    let folder = match session {
        Some(name) => {
            crate::browser_session::check_name(name)
                .map_err(|e| wry::Error::Io(std::io::Error::other(e)))?;
            // Without its own folder the session would share the default one.
            let folder = crate::browser_session::data_dir(name).ok_or_else(|| {
                wry::Error::Io(std::io::Error::other("no folder for the browser session"))
            })?;
            Some(folder)
        }
        None => crate::browser_data::data_dir(),
    };
    // A launch that dies inside WebKitGTK leaves the marker, and the next one starts in safe rendering.
    #[cfg(target_os = "linux")]
    crate::webkit_env::begin();
    // The web context needs GTK, which the web view library starts only when it builds the view.
    #[cfg(target_os = "linux")]
    if !gtk::is_initialized_main_thread() {
        // The web view library needs the X11 backend.
        gtk::gdk::set_allowed_backends("x11");
        gtk::init().map_err(|e| wry::Error::Io(std::io::Error::other(e)))?;
        // Never popped. When a tab closes, the web view library removes the X window of its page, and gpui the one
        // around it. They have a connection each, so the X server may see gpui's request first, and the page's window
        // is gone before the library names it. GDK ends the app for such an error unless a trap is set.
        gtk::gdk::error_trap_push();
    }
    let view = CONTEXTS.with_borrow_mut(|contexts| {
        let at = match contexts.iter().position(|(s, _)| s.as_deref() == session) {
            Some(at) => at,
            None => {
                contexts.push((session.map(str::to_owned), wry::WebContext::new(folder.clone())));
                contexts.len() - 1
            }
        };
        let builder = configure(wry::WebViewBuilder::new_with_web_context(&mut contexts[at].1));
        bounded(folder.as_deref(), || WebView::build(builder, window, cx))
    });
    #[cfg(target_os = "linux")]
    if view.is_ok() {
        crate::webkit_env::succeeded();
    }
    if let Ok(view) = &view {
        crate::session_cookies::opened(session, view, cx);
    }
    view
}

/// 저장한 로그인 정보를 채울 무엇.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum Fill<'a> {
    Login {
        username: &'a str,
        password: &'a str,
    },
    /// 아이디를 먼저 받은 폼의 다음 화면. 비밀번호 칸만 채운다(아이디를 엉뚱한 칸에 넣지 않게).
    Password {
        password: &'a str,
    },
    Otp {
        code: &'a str,
    },
}

/// 채우기 직전에 탭이 그 사이트인지 다시 본다. 다 읽은(이동 중이 아닌) 맨 위 문서 주소의 origin이
/// 저장한 origin과 정확히 같아야 한다. 이동 중이면 주소가 곧 바뀔 수 있어 채우지 않는다.
pub fn fill_target_ok(url: &str, loading: bool, origin: &str) -> Result<(), String> {
    if loading {
        return Err(
            "페이지가 아직 열리는 중이라 채우지 않았습니다. `cozzle browser wait`로 다 열린 뒤 다시 하세요".into(),
        );
    }
    match crate::logins::origin_of(url).filter(|_| url.contains("://")) {
        Some(now) if now == origin => Ok(()),
        _ => Err(format!(
            "지금 탭 주소가 {origin}이 아니라 채우지 않았습니다(사이트가 정확히 같을 때만 채웁니다)"
        )),
    }
}

/// The only page commands that run in a document where a saved login was filled. Everything else
/// (eval, html, storage, console, network, WebMCP tools, screenshot, and any command added later) is
/// refused there: it could read the field values, requests or logs holding them, or show a password
/// the page revealed. `snapshot` hides field values on such a document.
pub const ALLOWED_AFTER_FILL: &[&str] = &[
    "snapshot", "text", "wait", "ask", "click", "hover", "scroll", "draw", "press", "type", "select",
    "check", "uncheck", "drag", "upload", "fill", "perf",
];

/// Whether `op` may run on a document with a filled saved login, given the element targets it names.
/// Targets must be refs (`e12`) or `text:`: a CSS selector such as `input[value^="a"]` would let
/// wait, click or draw guess the password one letter at a time.
pub fn allowed_after_fill(op: &str, targets: &[String]) -> Result<(), String> {
    if !ALLOWED_AFTER_FILL.contains(&op) {
        return Err(format!(
            "이 페이지에 저장한 로그인 정보를 채워서 {op}를 막습니다. 새 페이지로 옮기면 풀립니다. 쓸 수 있는 것: {}",
            ALLOWED_AFTER_FILL.join("·")
        ));
    }
    let safe = |t: &String| {
        let t = t.trim();
        t.starts_with("text:")
            || t.strip_prefix('e')
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    match targets.iter().find(|t| !safe(t)) {
        Some(target) => Err(format!(
            "이 페이지에 저장한 로그인 정보를 채워서 CSS 선택자({target})를 받지 않습니다. snapshot의 ref(e12)나 text:글자를 쓰세요"
        )),
        None => Ok(()),
    }
}

/// How long a script or a fill holds up the linked pages.
const ANSWER_LIMIT: Duration = Duration::from_secs(15);

/// The answer of an agent's script, None when its page is gone. `script` ends with it, or after `too_long`.
async fn script_answer(
    answer: smol::channel::Receiver<String>,
    script: linked_pages::Script,
    too_long: impl Future<Output = ()>,
) -> Option<String> {
    let first = smol::future::or(async { Some(answer.recv().await.ok()) }, async {
        too_long.await;
        None
    });
    let Some(text) = first.await else {
        script.give_up();
        return answer.recv().await.ok();
    };
    drop(script);
    text
}

/// The answer of a fill, None when its page is gone. After `too_long` it stays on record as one that wrote.
async fn fill_answer(
    answer: smol::channel::Receiver<String>,
    fill: linked_pages::Fill,
    too_long: impl Future<Output = ()>,
) -> Option<String> {
    let first = smol::future::or(async { Some(answer.recv().await.ok()) }, async {
        too_long.await;
        None
    });
    let Some(text) = first.await else {
        drop(fill);
        return answer.recv().await.ok();
    };
    if text.as_deref().is_some_and(wrote_nothing) {
        fill.undo();
    }
    text
}

/// Whether the answer of the fill script clearly says that it filled nothing. No answer, or one that does not
/// parse, says nothing.
fn wrote_nothing(answer: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(answer).is_ok_and(|v| v["ok"] == serde_json::Value::Bool(false))
}

/// 채우기 스크립트. 인자는 JSON 값으로만 넣는다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn fill_script(origin: &str, fill: &Fill, submit: bool) -> String {
    let args = match fill {
        Fill::Login { username, password } => serde_json::json!({
            "origin": origin, "mode": "login", "username": username, "password": password, "submit": submit,
        }),
        Fill::Password { password } => serde_json::json!({
            "origin": origin, "mode": "password", "password": password, "submit": submit,
        }),
        Fill::Otp { code } => {
            serde_json::json!({ "origin": origin, "mode": "otp", "code": code, "submit": submit })
        }
    };
    include_str!("login_fill.js").replace("__ARGS__", &args.to_string())
}

fn is_browsable(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://") || lower == "about:blank"
}

/// A dialog that is open in a page linked to the one of `webview` (`Browser::webview_ptr`), and its tab. Linked
/// pages share one process, so it stops this one's scripts too.
pub fn linked_dialog(webview: usize) -> Option<(usize, serde_json::Value)> {
    crate::browser_popup::dialog_elsewhere(webview)
}

/// Whether the page of `webview` closed itself, and its tab with it.
pub fn page_has_closed(webview: usize) -> bool {
    crate::browser_popup::has_closed(webview)
}

/// The address a tab shows: the web view's, or the last one it reported when it reports none.
/// A blank page (a page process that ended, or a load not committed yet) never hides the last one.
fn shown_url(page: String, last: &str) -> String {
    if is_blank(&page) && !last.is_empty() { last.to_owned() } else { page }
}

/// Whether the address field may show the page address: not while the user types in it.
fn shows_page_address(focused: bool, edited: bool) -> bool {
    !(focused && edited)
}

/// No address, or `about:blank`: what a web view reports before a load commits or after its page ended.
pub fn is_blank(url: &str) -> bool {
    url.is_empty() || url.eq_ignore_ascii_case("about:blank")
}

/// Web and file pages: the addresses a tab can open again.
fn is_reopenable(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("file://")
}

/// Whether two addresses are the same page: only the `#` part may differ.
fn same_page(a: &str, b: &str) -> bool {
    let base = |u: &str| u.split('#').next().unwrap_or_default().to_owned();
    base(a) == base(b)
}

/// The drawing to save from a `browser draw` spec and the page's answer. A snapshot ref (`e12`)
/// does not survive a reload, so it becomes the CSS path the page found; a drawing on an element
/// also keeps that element's document rectangle, used when the element is not found again.
fn saved_drawing(spec: &serde_json::Value, answer: &serde_json::Value) -> serde_json::Value {
    let mut saved = spec.clone();
    // Whether the tab was in view when drawn is not part of the drawing.
    saved.as_object_mut().map(|o| o.remove("hidden"));
    let Some(target) = spec["target"].as_str() else {
        return saved;
    };
    let is_ref = target.len() > 1
        && target.starts_with('e')
        && target[1..].bytes().all(|b| b.is_ascii_digit());
    match answer["selector"].as_str().filter(|s| !s.is_empty()) {
        Some(selector) if is_ref => saved["target"] = selector.into(),
        None if is_ref => {
            saved.as_object_mut().map(|o| o.remove("target"));
        }
        _ => {}
    }
    let rect = &answer["rect"];
    if ["x", "y", "w", "h"].iter().all(|k| rect[k].is_number()) {
        for k in ["x", "y", "w", "h"] {
            saved[k] = rect[k].clone();
        }
    }
    saved
}

/// Whether a tab should open `last` again: its page process ended, or (in case that notice was
/// missed) the web view shows no page while nothing loads. Only web and file pages are reopened.
fn should_restore(ended: bool, page: &str, loading: bool, last: &str) -> bool {
    let reopenable = is_reopenable(last);
    let page_gone = (page.is_empty() || page.eq_ignore_ascii_case("about:blank")) && !loading;
    reopenable && (ended || page_gone)
}

/// Reloads of a lost page allowed within `LOST_RELOAD_WINDOW`; past that the tab waits for the user.
const LOST_RELOADS: usize = 3;
const LOST_RELOAD_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);
/// How often the toolbar checks whether a page finished loading.
const LOADING_REDRAW: std::time::Duration = std::time::Duration::from_millis(150);

/// Notes a reload of a lost page at `now` and says whether it may go ahead.
fn may_reload_lost_page(recent: &mut Vec<std::time::Instant>, now: std::time::Instant) -> bool {
    recent.retain(|at| now.duration_since(*at) < LOST_RELOAD_WINDOW);
    if recent.len() >= LOST_RELOADS {
        return false;
    }
    recent.push(now);
    true
}

/// file:// 주소가 든 폴더 주소(끝에 `/`). 로컬 파일이 아니면 None.
fn file_root(url: &str) -> Option<String> {
    let url = url.trim().split(['?', '#']).next()?;
    if !url.get(..7)?.eq_ignore_ascii_case("file://") {
        return None;
    }
    let root = &url[..=url.rfind('/')?];
    // `file://` 뒤에 경로가 없으면 범위를 정할 수 없다.
    if root.len() <= "file://".len() {
        return None;
    }
    // 디스크 맨 위·홈 폴더처럼 얕은 폴더(`/`, `/tmp/`, `/Users/me/`)는 범위가 너무 넓어 그 파일만 허락한다.
    let depth = root["file://".len()..].matches('/').count() - 1;
    Some(if depth < 3 { url.to_owned() } else { root.to_owned() })
}

/// Which frame a navigation targets and the address of the document that started it.
#[derive(Clone)]
pub struct Frame {
    /// The top-level document (or a new window).
    pub main: bool,
    /// Address of the document that started the navigation, if known.
    pub source: Option<String>,
    pub is_new_window: bool,
    /// Back or forward, also by a script of the page.
    pub is_history: bool,
}

/// Unknown counts as a top-level navigation with no known starter, the strictest case.
impl Default for Frame {
    fn default() -> Self {
        Self {
            main: true,
            source: None,
            is_new_window: false,
            is_history: false,
        }
    }
}

/// Whether the webview may go to `url`, deny by default. The handler also runs for iframes.
/// - web pages, `about:blank` and `about:srcdoc` (iframe `srcdoc`) always;
/// - `data:` only inside a frame, `blob:` inside a frame or at the top when the page that starts it
///   has the blob's origin;
/// - local files (any spelling of the `file` scheme) only inside the folder the user or an agent
///   opened, or exactly the one file opened when that folder was too shallow;
/// - nothing else (app links and other schemes).
fn may_navigate(url: &str, root: Option<&str>, frame: &Frame) -> bool {
    let url = url.trim();
    let Some((scheme, rest)) = url.split_once(':') else {
        return false;
    };
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" => true,
        "about" => {
            let page = rest.split(['?', '#']).next().unwrap_or_default();
            page.eq_ignore_ascii_case("blank") || page.eq_ignore_ascii_case("srcdoc")
        }
        "data" => !frame.main,
        "blob" => {
            !frame.main
                || frame
                    .source
                    .as_deref()
                    .and_then(origin_of)
                    .is_some_and(|source| origin_of(rest) == Some(source))
        }
        "file" => {
            file_root(url).is_some()
                && root.is_some_and(|root| {
                    if root.ends_with('/') {
                        url.starts_with(root)
                    } else {
                        url.split(['?', '#']).next() == Some(root)
                    }
                })
        }
        _ => false,
    }
}

pub(crate) fn percent_encode(text: &str, keep: &[u8]) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(byte).to_string()
            }
            _ if keep.contains(&byte) => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// 주소 칸에 적은 글을 주소로 바꾼다.
/// `localhost:3000`·IP는 http, 점이 든 낱말은 https, 나머지는 검색.
fn address_to_url(text: &str, search: SearchEngine) -> String {
    let text = text.trim();
    let one_word = !text.contains(char::is_whitespace);
    let host = text.split(['/', '?', '#']).next().unwrap_or_default();
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    let local = name == "localhost" || name.parse::<std::net::Ipv4Addr>().is_ok();
    if is_browsable(text) || file_root(text).is_some() {
        text.to_owned()
    } else if let Some(path) = text.strip_prefix("~/").and_then(|rest| {
        crate::sessions::home_dir().map(|home| home.join(rest).to_string_lossy().into_owned())
    }) {
        format!("file://{}", percent_encode(&path, b"/"))
    } else if text.starts_with('/') {
        format!("file://{}", percent_encode(text, b"/"))
    } else if one_word && local {
        format!("http://{text}")
    } else if one_word && !text.contains(':') && text.contains('.') {
        format!("https://{text}")
    } else {
        let query = percent_encode(text, b" ").replace(' ', "+");
        format!("{}{query}", search.prefix())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        SearchEngine, address_to_url, base64_decode, fit, origin_of, page_favicon, page_message,
        same_origin,
    };

    /// The short wait is only for a folder another browser holds; a free one may take long to start.
    #[cfg(target_os = "windows")]
    #[test]
    fn a_folder_counts_as_held_only_while_its_lockfile_is_open() {
        use std::os::windows::fs::OpenOptionsExt as _;
        const FILE_SHARE_READ: u32 = 1;
        let folder = std::env::temp_dir().join(format!("cozzle-held-{}", std::process::id()));
        let lockfile = folder.join("EBWebView").join("lockfile");
        std::fs::create_dir_all(lockfile.parent().expect("has a parent")).unwrap();
        assert!(!super::browser_holds(Some(&folder)), "no lockfile");
        // As the browser opens it.
        let held = std::fs::OpenOptions::new().write(true).create(true).share_mode(FILE_SHARE_READ).open(&lockfile);
        assert!(super::browser_holds(Some(&folder)));
        drop(held);
        assert!(!super::browser_holds(Some(&folder)), "left behind, not held");
        assert!(!super::browser_holds(None));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn page_cursor_messages_set_the_app_cursor() {
        use super::{CursorStyle, Notice, Source, page_cursor, route};
        let from = Source::Private { trusted: true };
        let msg = serde_json::json!({ "kind": "cursor", "cursor": "pointer" });
        let Some(Notice::Cursor(cursor)) = route(&msg, "https://a.test/", true, from) else {
            panic!("a cursor message is a cursor notice");
        };
        assert_eq!(cursor, CursorStyle::PointingHand);
        // Only the top-level document reports, and the page world cannot.
        assert!(route(&msg, "https://a.test/", false, from).is_none());
        assert!(route(&msg, "https://a.test/", true, Source::Page).is_none());
        assert_eq!(page_cursor("text"), CursorStyle::IBeam);
        assert_eq!(page_cursor("grab"), CursorStyle::OpenHand);
        assert_eq!(page_cursor("default"), CursorStyle::Arrow);
        assert_eq!(page_cursor("url(x.png) 0 0"), CursorStyle::Arrow);
    }

    #[test]
    fn page_cursor_applies_only_on_the_uncovered_page() {
        use super::mouse_on_page;
        use gpui_kit::{bounds, point, px, size};
        let page = bounds(point(px(10.), px(40.)), size(px(300.), px(200.)));
        assert!(mouse_on_page(page, point(px(20.), px(50.)), true));
        // A menu or palette drawn over the page keeps its own cursor.
        assert!(!mouse_on_page(page, point(px(20.), px(50.)), false));
        // The address bar above and the space right of the page are not the page.
        assert!(!mouse_on_page(page, point(px(20.), px(39.)), true));
        assert!(!mouse_on_page(page, point(px(310.), px(50.)), true));
    }

    #[test]
    fn popups_fit_their_page() {
        use super::{BAR_HEIGHT, panel_size, popup_size};
        assert_eq!(popup_size((None, None)), (500., 600.));
        assert_eq!(popup_size((Some(10.), Some(400.))), (320., 400.), "too small to read");
        assert_eq!(popup_size((Some(f32::NAN), Some(-5.))), (500., 600.));
        assert_eq!(panel_size((500., 600.), (1000., 900.)), (500., 600. + BAR_HEIGHT));
        assert_eq!(panel_size((3000., 3000.), (1000., 900.)), (976., 876.), "the page stays around it");
        assert_eq!(panel_size((500., 600.), (0., 0.)), (0., 0.));
    }

    #[test]
    fn address_field_shows_the_page_unless_the_user_types() {
        use super::shows_page_address;
        // A shown or restored tab focuses its empty field before the page commits.
        assert!(shows_page_address(true, false));
        assert!(shows_page_address(false, false));
        // Text the user is typing stays.
        assert!(!shows_page_address(true, true));
        // Typed text left behind in an unfocused field gives way to the page address.
        assert!(shows_page_address(false, true));
    }

    #[test]
    fn lost_page_keeps_its_address_and_reloads_without_looping() {
        use super::{LOST_RELOAD_WINDOW, may_reload_lost_page, should_restore, shown_url};
        use std::time::{Duration, Instant};
        let last = "https://example.com/a";
        // The web view reports no address once its page process ended.
        assert_eq!(shown_url(String::new(), last), last);
        assert_eq!(shown_url("https://example.com/b".into(), last), "https://example.com/b");
        // A blank page (ended, or a load not committed yet) never hides the real address.
        assert_eq!(shown_url("about:blank".into(), last), last);
        assert_eq!(shown_url("ABOUT:BLANK".into(), last), last);
        assert_eq!(shown_url("about:blank".into(), ""), "about:blank");
        // Ended: reload even if the web view still names a page (WebView2 shows its error page).
        assert!(should_restore(true, last, false, last));
        // Missed notice: a blank web view with a known page is restored, unless it is loading.
        assert!(should_restore(false, "", false, last));
        assert!(should_restore(false, "about:blank", false, last));
        assert!(!should_restore(false, "", true, last));
        assert!(!should_restore(false, last, false, last));
        // Nothing to reopen: a new tab, or a page that was blank on purpose.
        assert!(!should_restore(true, "", false, ""));
        assert!(!should_restore(true, "", false, "about:blank"));
        assert!(should_restore(true, "", false, "file:///tmp/a.html"));

        let start = Instant::now();
        let mut recent = Vec::new();
        for i in 0..3 {
            assert!(may_reload_lost_page(&mut recent, start + Duration::from_secs(i)));
        }
        // A page that keeps ending its process stops reloading by itself...
        assert!(!may_reload_lost_page(&mut recent, start + Duration::from_secs(5)));
        // ...until the window has passed.
        assert!(may_reload_lost_page(&mut recent, start + LOST_RELOAD_WINDOW + Duration::from_secs(3)));
    }

    #[test]
    fn login_asks_answer_in_order_only_by_click_and_deny_when_dropped() {
        use super::{LOGIN_ASK_SETTLE, LoginAsks, pointer_click};
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let later = |ms: u64| start + Duration::from_millis(ms);
        let mut asks = LoginAsks::default();
        let first = asks.push("t".into(), "a".into(), start);
        let second = asks.push("t".into(), "b".into(), later(10));
        // The same request while one waits is refused, not queued.
        let duplicate = asks.push("t".into(), "a".into(), later(20));
        assert!(smol::block_on(duplicate.recv()).is_err());
        let (first_id, second_id) = (asks.first().unwrap().id, asks.list[1].id);
        // Allow right after the card appears is ignored.
        assert!(!asks.answer(first_id, true, later(100)));
        let settled = start + LOGIN_ASK_SETTLE;
        // A button drawn for another request answers nothing.
        assert!(!asks.answer(second_id, true, settled));
        assert!(asks.answer(first_id, true, settled));
        assert_eq!(first.try_recv(), Ok(true));
        assert!(second.try_recv().is_err(), "the second request still waits");
        // A second click on the old card, or a quick click on the new one, does not approve it.
        assert!(!asks.answer(first_id, true, settled + LOGIN_ASK_SETTLE));
        assert!(!asks.answer(second_id, true, settled + Duration::from_millis(100)));
        // Deny needs no wait.
        assert!(asks.answer(second_id, false, settled + Duration::from_millis(100)));
        assert_eq!(second.try_recv(), Ok(false));
        // A closed tab drops its requests; the caller reads that as a denial.
        let third = asks.push("t".into(), "c".into(), later(2000));
        drop(asks);
        assert!(smol::block_on(third.recv()).is_err());
        // Keyboard activation must never approve.
        assert!(!pointer_click(&gpui_kit::ClickEvent::default()));
        // Approval is remembered per site and account, for this run only.
        crate::logins::allow_agent("https://ask.test", "a");
        assert!(crate::logins::agent_allowed("https://ask.test", "a"));
        assert!(!crate::logins::agent_allowed("https://ask.test", "b"));
        assert!(!crate::logins::agent_allowed("https://other.ask.test", "a"));
    }

    #[test]
    fn a_late_store_answer_offers_nothing_on_another_site() {
        use std::time::Duration;
        let now = Duration::from_secs(1);
        assert!(super::still_offered(now, "https://a.test/in", "https://a.test/home"));
        for page in ["https://b.test/", "http://a.test/", "https://x.a.test/", "about:blank"] {
            assert!(!super::still_offered(now, "https://a.test/in", page), "{page}");
        }
        assert!(!super::still_offered(now, "about:blank", "about:blank"));
        assert!(!super::still_offered(Duration::from_secs(61), "https://a.test/in", "https://a.test/"));
    }

    #[test]
    fn reads_submitted_sign_ins_only_from_https_top_documents() {
        use super::SignIn;
        let submitted = |body: &str, url: &str, main: bool| match super::sign_in(body, url, main) {
            Some(SignIn::Submitted(sign_in)) => Some(sign_in),
            _ => None,
        };
        let body = r#"{"kind":"submitted","username":" me ","password":"pw"}"#;
        let sign_in = submitted(body, "https://Bank.test/login", true).unwrap();
        assert_eq!(sign_in.origin, "https://bank.test");
        assert_eq!((sign_in.username.as_str(), sign_in.password.as_str()), ("me", "pw"));
        assert!(!sign_in.agent);
        // http, a subframe, another kind or no password: nothing.
        assert!(submitted(body, "http://bank.test/login", true).is_none());
        assert!(submitted(body, "https://bank.test/login", false).is_none());
        assert!(submitted(r#"{"kind":"focus","password":"pw"}"#, "https://a.test", true).is_none());
        assert!(submitted(r#"{"kind":"submitted","username":"me"}"#, "https://a.test", true).is_none());
        // An agent-touched document reports no secrets and still counts, to suppress the bar.
        let agent = submitted(r#"{"kind":"submitted","agent":true}"#, "https://a.test", true);
        let agent = agent.unwrap();
        assert!(agent.agent && agent.password.is_empty());
        // The other messages carry no password, and obey the same frame rules.
        let page = "https://a.test/join";
        assert!(matches!(super::sign_in(r#"{"kind":"worked"}"#, page, true), Some(SignIn::Worked)));
        assert!(matches!(super::sign_in(r#"{"kind":"unclear"}"#, page, true), Some(SignIn::Unclear)));
        assert!(super::sign_in(r#"{"kind":"worked"}"#, page, false).is_none());
        let typed = |body: &str| match super::sign_in(body, page, true) {
            Some(SignIn::Username(typed)) => typed,
            _ => panic!("username"),
        };
        let name = typed(r#"{"kind":"username","username":"a@b.c"}"#).expect("a typed username");
        assert_eq!((name.origin.as_str(), name.username.as_str()), ("https://a.test", "a@b.c"));
        // An agent typed it, or it is no username.
        assert!(typed(r#"{"kind":"username"}"#).is_none());
        let long = format!(r#"{{"kind":"username","username":"{}"}}"#, "a".repeat(super::USERNAME_MAX + 1));
        assert!(typed(&long).is_none());
    }

    /// Runs the capture script against a table of form shapes. node runs it; skipped without node.
    #[test]
    fn captures_the_login_of_each_form_shape() {
        let Ok(node) = std::process::Command::new("node").arg("--version").output() else {
            return;
        };
        if !node.status.success() {
            return;
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let out = std::process::Command::new("node")
            .arg(root.join("tests/fixtures/login_capture.test.js"))
            .arg(root.join("src/login_capture.js"))
            .output()
            .expect("node just ran");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }

    fn bar(username: &str, saved: &[&str]) -> super::SaveOffer {
        super::SaveOffer {
            origin: "https://a.test".into(),
            username: zeroize::Zeroizing::new(username.into()),
            field: None,
            saved: saved.iter().map(|s| s.to_string()).collect(),
            password: zeroize::Zeroizing::new(crate::login_vault::tests::new_password()),
            url: "https://a.test/join".into(),
            steps: 0,
            shown: std::time::Instant::now(),
            error: None,
        }
    }

    #[test]
    fn the_save_bar_outlives_the_next_steps_of_the_same_site() {
        use std::time::Duration;
        let (soon, later) = (Duration::from_secs(1), Duration::from_secs(30));
        let mut offer = bar("me", &[]);
        // The sign-up's own redirects, then a code step and a welcome page. The next page is another matter.
        assert!(offer.keeps(soon, "https://a.test/joined"));
        assert!(offer.keeps(later, "https://a.test/code"));
        assert!(offer.keeps(later, "https://a.test/code"), "a reload is no step");
        assert!(offer.keeps(later, "https://a.test/welcome"));
        assert!(!offer.keeps(later, "https://a.test/shop"));
        assert!(!bar("me", &[]).keeps(later, "https://b.test/"), "another site");
    }

    /// Two pages: what looked like an account on the first is a password on the second.
    #[test]
    fn a_password_is_never_offered_as_the_username() {
        use super::{SignIn, SignInMemory};
        let page = "https://a.test/join";
        let first = |name: &str| {
            let body = serde_json::json!({ "kind": "username", "username": name }).to_string();
            let Some(SignIn::Username(typed)) = super::sign_in(&body, page, true) else {
                panic!("a username");
            };
            SignInMemory { typed, ..Default::default() }
        };
        let second = |username: &str, password: &str, is_change: bool| {
            let body = serde_json::json!({
                "kind": "submitted", "username": username, "password": password, "isNew": true, "isChange": is_change,
            });
            let Some(SignIn::Submitted(submitted)) = super::sign_in(&body.to_string(), page, true) else {
                panic!("a submit");
            };
            submitted
        };
        let login = |username: &str| crate::logins::Login {
            origin: "https://a.test".into(),
            username: username.into(),
            note: String::new(),
            totp: false,
        };
        let saved = [login("me"), login("you")];
        // [typed on the first page, username on the second, password, a change, account, still remembered]
        for (case, (typed, username, password, is_change, account, kept)) in [
            ("me", "", "pw", false, "me", true),
            ("pw", "", "pw", false, "", false),
            ("pw", "", " pw ", false, "", false),
            ("pw", "me", "pw", false, "me", false),
            ("me", "pw", "pw", false, "", true),
            // A change: the first page may have held the current password, so only a saved name stays.
            ("old", "", "pw", true, "", false),
            ("me", "", "pw", true, "me", true),
        ]
        .into_iter()
        .enumerate()
        {
            let mut memory = first(typed);
            memory.submit(second(username, password, is_change), &saved);
            assert_eq!(memory.typed.is_some(), kept, "case {case}");
            let submitted = memory.submitted.take().expect("just submitted");
            let offered = memory.account_for(&submitted, &saved).expect("an offer");
            assert!(offered.as_str() == account, "case {case}");
        }
        // A name that comes in after the submit, and a saved account that is the password.
        let submitted = second("", "pw", false);
        assert!(first("pw").account_for(&submitted, &[]).expect("an offer").is_empty());
        let saved = [login("pw")];
        let mut reset = second("", "pw", false);
        reset.form.bare = true;
        assert!(SignInMemory::default().account_for(&reset, &saved).expect("an offer").is_empty());
    }

    /// Nothing of a sign-in stays behind: not after its time, and not on another site. An answered bar and
    /// a closed tab drop the same values, and dropping wipes them (`Zeroizing`).
    #[test]
    fn a_tab_forgets_the_sign_in() {
        use super::{REMEMBERED, SUBMIT_FRESH, SignIn, SignInMemory};
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let full = || {
            let body = r#"{"kind":"submitted","username":"me","password":"pw"}"#;
            let Some(SignIn::Submitted(mut submitted)) = super::sign_in(body, "https://a.test/join", true) else {
                panic!("a submit");
            };
            submitted.url = "https://a.test/join".into();
            let body = r#"{"kind":"username","username":"me"}"#;
            let Some(SignIn::Username(typed)) = super::sign_in(body, "https://a.test/join", true) else {
                panic!("a username");
            };
            let mut memory = SignInMemory { submitted: Some(submitted), typed, ..Default::default() };
            memory.offer = Some(bar("me", &[]));
            memory
        };
        let held = |m: &SignInMemory| (m.submitted.is_some(), m.typed.is_some(), m.offer.is_some());
        // All of them were made after `start`, so add a little for the time in between.
        let slack = Duration::from_secs(30);
        let mut memory = full();
        memory.expire(start);
        assert_eq!(held(&memory), (true, true, true));
        memory.expire(start + SUBMIT_FRESH + slack);
        assert_eq!(held(&memory), (false, true, true));
        memory.expire(start + REMEMBERED + slack);
        assert_eq!(held(&memory), (false, false, false));

        // The submit is handed over once, to become the bar.
        let mut memory = full();
        assert!(memory.moved(false, "https://a.test/join", Instant::now()).is_none(), "the page stayed");
        assert!(memory.moved(true, "https://a.test/join", Instant::now()).is_some());
        assert!(memory.moved(true, "https://a.test/join", Instant::now()).is_none());
        // A second try on the same site still knows the name.
        memory.leave_site("https://a.test/join");
        assert_eq!(held(&memory), (false, true, true));
        // Another site, past the sign-in's own redirects.
        memory.moved(true, "https://b.test/", start + slack);
        memory.leave_site("https://b.test/");
        assert_eq!(held(&memory), (false, false, false));
        // The store is still reading: each way to call the submit off reaches it there too.
        type CallOff = fn(&mut SignInMemory, Instant);
        let reading = |call_off: CallOff| {
            let mut memory = full();
            memory.checking = memory.submitted.take();
            // The sign-in led to another site, as with accounts.* and www.*.
            memory.checking.as_mut().expect("a submit").url = "https://b.test/home".into();
            call_off(&mut memory, Instant::now());
            memory.checking.is_some()
        };
        assert!(reading(|_, _| ()));
        assert!(reading(|m, _| m.sent_back("another")));
        assert!(!reading(|m, _| m.sent_back("me")), "the site refused it");
        assert!(reading(|m, _| m.leave_site("https://b.test/next")));
        assert!(!reading(|m, _| m.leave_site("https://c.test/")), "another site");
        assert!(!reading(|m, _| m.cancel()), "the user closed the form");
        assert!(!reading(|m, now| m.expire(now + SUBMIT_FRESH)), "too old");
        assert!(!reading(|m, _| drop(m.answer())), "another bar was answered");
        // An answer takes the bar and leaves nothing.
        let mut memory = full();
        assert!(memory.answer().is_some());
        assert_eq!(held(&memory), (false, false, false));
        // An old submit offers nothing.
        assert!(full().moved(true, "https://a.test/", start + SUBMIT_FRESH + slack).is_none());
    }

    // Parking a hidden page outside the window (and the AppKit rect types) exists only on macOS.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_parked_page_does_not_meet_the_window() {
        use objc2_foundation::{NSPoint, NSRect, NSSize};
        let window = NSRect::new(NSPoint::new(0., 0.), NSSize::new(800., 600.));
        let page = |x: f64| NSRect::new(NSPoint::new(x, 40.), NSSize::new(500., 400.));
        assert!(super::rects_meet(page(200.), window));
        assert!(super::rects_meet(page(-499.), window));
        // `park`: 창 왼쪽 완전히 밖.
        assert!(!super::rects_meet(page(-500. - 64.), window));
        assert!(!super::rects_meet(page(-500.), window));
    }

    #[test]
    fn lost_page_releases_are_found_at_the_next_press() {
        use super::stale_page_buttons;
        let (left, right) = (1, 2);
        // A right press on the page lost its release (context menu); a left press anywhere ends it.
        assert_eq!(stale_page_buttons(right, left, left), right);
        // Pressing the same button again means its release was lost, held or not.
        assert_eq!(stale_page_buttons(left, left, left), left);
        // A right button still held while left is pressed is a real chord, not lost.
        assert_eq!(stale_page_buttons(right, left | right, left), 0);
        assert_eq!(stale_page_buttons(0, 0, left), 0);
    }

    #[test]
    fn app_press_drags_skip_native_marking() {
        use super::{Route, drag_route};
        assert_eq!(drag_route(1, false), Route::Press);
        // 앱 화면에서 누른 끌기만 기본 길로. 웹뷰에서 누른 끌기는 웹뷰가 받게 원래 길로.
        assert_eq!(drag_route(6, false), Route::Plain);
        assert_eq!(drag_route(27, false), Route::Plain);
        assert_eq!(drag_route(6, true), Route::Original);
        assert_eq!(drag_route(2, false), Route::Release);
        // 움직임·바퀴는 건드리지 않는다.
        assert_eq!(drag_route(5, false), Route::Original);
        assert_eq!(drag_route(22, false), Route::Original);
    }

    #[test]
    fn side_buttons_on_a_page_go_to_the_app_only() {
        use super::{Route, is_for_history};
        let (middle, back, forward) = (2, 3, 4);
        for side in [back, forward] {
            assert!(is_for_history(&Route::Press, side, || true));
            // Outside a page the press goes its normal way. The release never reaches a page.
            assert!(!is_for_history(&Route::Press, side, || false));
            assert!(is_for_history(&Route::Release, side, || false));
            assert!(!is_for_history(&Route::Original, side, || true));
        }
        for other in [0, 1, middle, 5] {
            assert!(!is_for_history(&Route::Press, other, || true));
            assert!(!is_for_history(&Route::Release, other, || true));
        }
        // A swipe that stands for a button has its direction in one of its two events.
        assert_eq!([1., -1., 0.].map(super::swiped_button), [Some(back), Some(forward), None]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_swipe_gives_the_app_a_press_with_its_release() {
        use objc2::msg_send;
        use objc2::rc::Retained;
        use objc2::runtime::AnyObject;
        let none: Option<&AnyObject> = None;
        // Any event does for the swipe. NSEventTypeMouseMoved. SAFETY: the class method gets its documented arguments.
        let swipe: Retained<AnyObject> = unsafe {
            msg_send![
                objc2::class!(NSEvent),
                mouseEventWithType: 5usize,
                location: objc2_foundation::NSPoint::new(30., 40.),
                modifierFlags: 0usize,
                timestamp: 0f64,
                windowNumber: 0isize,
                context: none,
                eventNumber: 0isize,
                clickCount: 0isize,
                pressure: 0f32
            ]
        };
        for side in [3, 4] {
            let click = super::side_click(&swipe, side).expect("AppKit makes events without a window");
            let seen = click.map(|(kind, event)| {
                // SAFETY: a mouse event has both.
                let (is, number): (usize, isize) = unsafe { (msg_send![&event, type], msg_send![&event, buttonNumber]) };
                (kind, is, number)
            });
            assert_eq!(seen, [(25, 25, side as isize), (26, 26, side as isize)]);
        }
    }

    #[test]
    fn decodes_base64_favicons() {
        assert_eq!(base64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode("aGk").unwrap(), b"hi");
        assert_eq!(base64_decode("+/8=").unwrap(), [0xFB, 0xFF]);
        assert!(base64_decode("a b").is_none());
        let png = [
            &b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..],
            &32u32.to_be_bytes(),
            &32u32.to_be_bytes(),
        ]
        .concat();
        let b64 = |bytes: &[u8]| {
            const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            bytes
                .chunks(3)
                .flat_map(|c| {
                    let n = c
                        .iter()
                        .enumerate()
                        .fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
                    (0..=c.len()).map(move |i| A[(n >> (18 - 6 * i) & 63) as usize] as char)
                })
                .collect::<String>()
        };
        let message = |png: &[u8]| serde_json::json!({"kind": "favicon", "png": b64(png)});
        assert_eq!(page_favicon(&message(&png)).unwrap(), png);
        let mut huge = png.clone();
        huge[16..20].copy_from_slice(&100_000u32.to_be_bytes());
        assert!(page_favicon(&message(&huge)).is_none());
        assert!(page_favicon(&message(b"not a png at all, no header here")).is_none());
        // A body too long to be a small icon is not even decoded.
        let long = serde_json::json!({"kind": "favicon", "png": "A".repeat(64 * 1024 + 4)});
        assert!(page_favicon(&long).is_none());
        assert!(page_favicon(&serde_json::json!({"kind": "key", "key": "a"})).is_none());
        assert!(page_message(r#"{"secret":"x","kind":"key"}"#, "y").is_none());
        assert!(
            page_message(r#"{"secret":"y","m":{"kind":"key"}}"#, "y").unwrap()["kind"] == "key"
        );
        assert_eq!(
            origin_of("https://a.b:8080/x?y").as_deref(),
            Some("https://a.b:8080")
        );
        assert!(same_origin("https://a.b/x", "https://a.b"));
        assert!(same_origin("https://a.b", "https://a.b"));
        assert!(!same_origin("https://a.b.c/", "https://a.b"));
    }

    #[test]
    fn fits_devices_without_growing() {
        assert_eq!(fit((390., 844.), (1000., 1000.)), (1., 390., 844.));
        let (scale, w, h) = fit((1920., 1080.), (960., 1080.));
        assert_eq!((scale, w, h), (0.5, 960., 540.));
    }

    #[test]
    fn fills_only_the_committed_exact_origin() {
        use super::fill_target_ok;
        let site = "https://bank.test";
        assert!(fill_target_ok("https://bank.test/login", false, site).is_ok());
        // 이동 중이면 주소가 곧 바뀔 수 있어 채우지 않는다.
        assert!(fill_target_ok("https://bank.test/login", true, site).is_err());
        // 하위 도메인·스킴·포트·다른 사이트·빈 페이지는 다른 origin이다.
        for url in [
            "https://evil.bank.test/login",
            "http://bank.test/login",
            "https://bank.test:8443/login",
            "https://bank.test.evil.com/",
            "about:blank",
            "",
        ] {
            assert!(fill_target_ok(url, false, site).is_err(), "{url}");
        }
    }

    #[test]
    fn fill_lock_is_tied_to_the_document() {
        // 잠금은 시간이 아니라 문서에 붙는다: 채우기 스크립트가 떨어진 세계의 전역에 표시를 남기고
        // (새 문서면 사라진다), 앱은 그 표시를 물어 막는다.
        let js = include_str!("login_fill.js");
        assert!(js.contains("if (value.ok) window.__cozzleFilled = true;"));
        assert!(js.contains("if (a.mode !== \"probe\" && window.__cozzleScripted)"));
        for op in [
            "eval", "html", "storage", "console", "network", "tools", "call", "screenshot",
            "markdown", "find", "extract", "changes",
            "some-new-command",
        ] {
            assert!(super::allowed_after_fill(op, &[]).is_err(), "{op}");
        }
    }

    /// The linked pages go on after an answer, after the page is gone and after too long a wait.
    #[test]
    fn a_script_or_fill_that_ended_holds_up_nothing() {
        use super::{Page, Refused, fill_answer, script_answer};
        let never = || std::future::pending::<()>();
        let channel = || smol::channel::bounded::<String>(1);
        // Pages without an engine have no address, so each of them reaches the other.
        let is_busy = |page: &std::rc::Rc<Page>| matches!(page.start_fill(), Err(Refused::Busy));

        let shop = Page::new();
        let popup = shop.open(true, true);
        let script = shop.start_script().expect("nothing was filled");
        let (sender, answer) = channel();
        drop(sender);
        assert_eq!(smol::block_on(script_answer(answer, script, never())), None, "the page is gone");
        assert!(!is_busy(&popup));
        let script = shop.start_script().expect("nothing was filled");
        let (sender, answer) = channel();
        smol::block_on(async {
            let mut waits = std::pin::pin!(script_answer(answer, script, async {}));
            assert!(smol::future::poll_once(&mut waits).await.is_none(), "still waits for the late answer");
            assert!(!is_busy(&popup), "but holds up nothing");
            sender.try_send("1".into()).expect("room for one");
            assert_eq!(waits.await.as_deref(), Some("1"));
        });

        let (failed, filled) = (r#"{"ok":false}"#, r#"{"ok":true}"#);
        for (text, is_on_record) in [(Some(failed), false), (Some(filled), true), (None, true)] {
            let shop = Page::new();
            let popup = shop.open(true, true);
            let fill = popup.start_fill().expect("no script ran");
            let (sender, answer) = channel();
            if let Some(text) = text {
                sender.try_send(text.into()).expect("room for one");
            }
            drop(sender);
            assert_eq!(smol::block_on(fill_answer(answer, fill, never())).as_deref(), text);
            let refused = shop.start_script().err();
            assert_eq!(refused, is_on_record.then_some(Refused::Alone), "{text:?}");
        }
    }

    #[test]
    fn document_marks_fail_closed() {
        use super::DocMarks;
        let m = DocMarks::default();
        assert!(!m.filled());
        // Filled from the moment the script is sent, before any answer.
        let t = m.fill_started();
        assert!(m.filled());
        // A missing, unreadable or successful answer keeps the mark.
        m.fill_answered(t, "");
        m.fill_answered(t, "not json");
        m.fill_answered(t, r#"{"ok":true}"#);
        assert!(m.filled());
        // Only a clear failure (the script wrote nothing) takes it back.
        m.fill_answered(t, r#"{"ok":false,"error":"no fields"}"#);
        assert!(!m.filled());
        // A late failure answer for an older fill does not clear a newer one.
        let old = m.fill_started();
        m.committed();
        let new = m.fill_started();
        m.fill_answered(old, r#"{"ok":false}"#);
        assert!(m.filled());
        // A new document clears it.
        m.committed();
        assert!(!m.filled());
        let _ = new;
        // Back/forward after an eval: the cached page may still run that script, so no fill.
        let e = DocMarks::default();
        e.mark_scripted();
        e.committed();
        assert!(!e.scripted());
        e.navigating();
        assert!(e.scripted());
        e.committed();
        assert!(!e.scripted());
        // Back/forward after a fill: no commit may come (cached page), so it stays filled.
        m.navigating();
        assert!(m.filled());
        m.committed();
        assert!(!m.filled());
        // Without any fill in the tab, navigating blocks nothing.
        let fresh = DocMarks::default();
        fresh.navigating();
        assert!(!fresh.filled());
        // The eval mark is per document too.
        fresh.mark_scripted();
        assert!(fresh.scripted());
        fresh.committed();
        assert!(!fresh.scripted());
    }

    #[test]
    fn filled_documents_take_only_refs_and_text_targets() {
        use super::allowed_after_fill;
        let t = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(allowed_after_fill("click", &t(&["e12"])).is_ok());
        assert!(allowed_after_fill("wait", &t(&["text:Signed in"])).is_ok());
        assert!(allowed_after_fill("snapshot", &[]).is_ok());
        for target in ["input[type=password][value^=\"a\"]", "#pw", "e", "e1x", "button"] {
            for op in ["wait", "click", "hover", "draw", "scroll"] {
                assert!(allowed_after_fill(op, &t(&[target])).is_err(), "{op} {target}");
            }
        }
    }

    /// eval 표시와 채움 확인이 한 스크립트라, 채우기가 어느 쪽에 끼든 "채운 문서에서 eval"이 되지 않는다.
    /// 떨어진 세계 하나를 node 전역 하나로 흉내 낸다. node가 없으면 건너뛴다.
    #[test]
    fn eval_mark_and_fill_check_do_not_race() {
        let Ok(node) = std::process::Command::new("node").arg("--version").output() else {
            return;
        };
        if !node.status.success() {
            return;
        }
        let fill = super::fill_script(
            "https://a.test",
            &super::Fill::Otp { code: "123456" },
            false,
        );
        let script = format!(
            "const vm = require('vm');
             const world = () => {{ const w = {{ location: {{ origin: 'https://a.test' }} }}; w.window = w; w.top = w; return vm.createContext(w); }};
             const check = {check}, fill = {fill};
             // eval 쪽이 먼저: 표시를 본 채우기는 거절하고 채움 표시를 남기지 않는다.
             let w = world();
             if (vm.runInContext(check, w) !== 'false') throw 'check';
             if (JSON.parse(vm.runInContext(fill, w)).ok !== false || w.__cozzleFilled) throw 'fill ran after eval mark';
             // 채우기가 먼저: 확인이 true를 돌려 eval을 막는다.
             w = world();
             w.__cozzleFilled = true;
             if (vm.runInContext(check, w) !== 'true') throw 'eval allowed after fill';
             // 표시만 적고 확인은 따로 하면 안 된다.
             if (!{check}.startsWith('window.__cozzleScripted = true;')) throw 'order';",
            check = serde_json::Value::from(super::filled_check_script(true)),
            fill = serde_json::Value::from(fill),
        );
        let out = std::process::Command::new("node")
            .args(["-e", &script])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            super::filled_check_script(false),
            "String(window.__cozzleFilled === true)"
        );
    }

    /// 값을 숨길 칸 판정(secret_field.js)을 node로 돌려 본다. node가 없으면 건너뛴다.
    #[test]
    fn hides_password_and_otp_values() {
        let Ok(node) = std::process::Command::new("node").arg("--version").output() else {
            return;
        };
        if !node.status.success() {
            return;
        }
        let script = format!(
            "const f = {};
             const el = (o) => ({{ type: 'text', autocomplete: '', name: '', id: '', placeholder: '', maxLength: -1, getAttribute: () => null, ...o }});
             const hidden = [el({{ type: 'password' }}), el({{ autocomplete: 'one-time-code' }}), el({{ name: 'otp' }}),
               el({{ id: 'totp-code' }}), el({{ placeholder: '인증번호' }}), el({{ name: 'verification_code' }}), el({{ maxLength: 1, type: 'tel' }})];
             const shown = [el({{ name: 'q' }}), el({{ type: 'email', name: 'email' }}), el({{ name: 'search', maxLength: 80 }})];
             if (!hidden.every(f) || shown.some(f)) process.exit(1);",
            include_str!("secret_field.js")
        );
        let out = std::process::Command::new("node")
            .args(["-e", &script])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// The Linux and Windows sender produces a message `page_message` accepts. node runs it; skipped
    /// without node.
    #[test]
    fn secret_sender_round_trips() {
        let Ok(node) = std::process::Command::new("node").arg("--version").output() else {
            return;
        };
        if !node.status.success() {
            return;
        }
        let script = format!(
            "const window = {{ ipc: {{ postMessage: (s) => console.log(s) }} }};
             ({})({{ kind: 'key', key: 'w', cmd: true }});",
            super::secret_post("abc123")
        );
        let out = std::process::Command::new("node")
            .args(["-e", &script])
            .output()
            .unwrap();
        let body = String::from_utf8_lossy(&out.stdout);
        let value = super::page_message(body.trim(), "abc123").expect("signed message");
        assert_eq!(value["key"], "w");
    }

    /// What the page script reports while a modifier is held. node runs it; skipped without node.
    #[test]
    fn page_script_reports_uses_of_a_held_modifier() {
        let Ok(node) = std::process::Command::new("node").arg("--version").output() else {
            return;
        };
        if !node.status.success() {
            return;
        }
        let stubs = "
            const on = {};
            const listen = (type, f) => (on[type] ||= []).push(f);
            globalThis.window = globalThis;
            window.top = window;
            window.addEventListener = listen;
            globalThis.document = { readyState: 'loading', addEventListener: () => {} };
            const sent = [];
            const fire = (type, e) => {
                sent.length = 0;
                const event = { isTrusted: true, timeStamp: 0, target: window, preventDefault() {}, stopPropagation() {}, ...e };
                for (const f of on[type] || []) f(event);
                return sent.map((m) => m.kind + ':' + (m.key ?? '') + ':' + ['cmd', 'alt', 'ctrl', 'shift'].filter((k) => m[k])).join(' ');
            };";
        let checks = "
            const cmd = { metaKey: true };
            console.log(JSON.stringify([
                fire('keydown', { key: 'Meta', ...cmd }),
                fire('keydown', { key: 'c', code: 'KeyC', ...cmd }),
                fire('keydown', { key: 't', code: 'KeyT', ...cmd }),
                fire('keydown', { key: 'x', code: 'KeyX', ctrlKey: true }),
                fire('keydown', { key: 'x', code: 'KeyX' }),
                fire('pointerdown', cmd),
                fire('pointerdown', {}),
                fire('pointerdown', { ...cmd, isTrusted: false }),
                fire('pointermove', { ...cmd, buttons: 0, timeStamp: 1000 }),
                fire('pointermove', { ...cmd, buttons: 1, timeStamp: 2000 }),
                fire('wheel', { ...cmd, deltaX: 0, deltaY: 0, timeStamp: 3000 }),
                fire('wheel', { ...cmd, deltaX: 0, deltaY: 4, timeStamp: 4000 }),
                fire('wheel', { ...cmd, deltaX: 0, deltaY: 4, timeStamp: 4050 }),
                fire('blur', {}),
                fire('blur', { target: {} }),
            ]));";
        let script = format!("{stubs}{}{checks}", super::private_script("((m) => sent.push(m))"));
        let out = std::process::Command::new("node").args(["-e", &script]).output().unwrap();
        let error = String::from_utf8_lossy(&out.stderr);
        let got: Vec<String> = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {error}"));
        let used = "key::cmd";
        assert_eq!(
            got,
            [
                "mods::cmd", used, "key:t:cmd", "key::ctrl", "", used, "", "", "", used, "", used, "", "mods::", "",
            ]
        );
    }

    #[test]
    fn fill_script_carries_values_only_as_json() {
        let fill = super::Fill::Login {
            username: "u\"); alert(1); (\"",
            password: &crate::login_vault::tests::new_password(),
        };
        let js = super::fill_script("https://a.test", &fill, true);
        assert!(!js.contains("__ARGS__"));
        assert!(js.contains(r#""username":"u\"); alert(1); (\"""#));
    }

    #[test]
    fn turns_text_into_addresses() {
        let address_to_url = |text: &str| address_to_url(text, SearchEngine::Google);
        assert_eq!(address_to_url("localhost:3000"), "http://localhost:3000");
        assert_eq!(
            address_to_url("127.0.0.1:8080/a"),
            "http://127.0.0.1:8080/a"
        );
        assert_eq!(address_to_url("buzzle.tools"), "https://buzzle.tools");
        assert_eq!(address_to_url("https://a.b/c"), "https://a.b/c");
        assert_eq!(
            address_to_url("버즐 빌더"),
            "https://www.google.com/search?q=%EB%B2%84%EC%A6%90+%EB%B9%8C%EB%8D%94"
        );
        assert_eq!(
            super::address_to_url("a b", SearchEngine::Naver),
            "https://search.naver.com/search.naver?query=a+b"
        );
        assert_eq!(
            address_to_url("a+b c"),
            "https://www.google.com/search?q=a%2Bb+c"
        );
        assert_eq!(address_to_url("file:///tmp/x.gif"), "file:///tmp/x.gif");
        assert_eq!(address_to_url("/tmp/a b.html"), "file:///tmp/a%20b.html");
        // A path under the home folder opens as a local file there.
        let home = address_to_url("~/site/a b.html");
        assert!(home.starts_with("file://") && home.ends_with("a%20b.html"), "{home}");
        #[cfg(unix)]
        {
            let dir = crate::sessions::home_dir().expect("HOME is set in tests");
            let dir = super::percent_encode(&dir.to_string_lossy(), b"/");
            assert_eq!(home, format!("file://{dir}/site/a%20b.html"));
        }
    }

    #[test]
    fn only_opened_folders_allow_file_navigation() {
        use super::{Frame, file_root};
        let top = Frame::default();
        let may_navigate = |url: &str, root: Option<&str>| super::may_navigate(url, root, &top);
        let root = file_root("file:///Users/me/demo/index.html?x#y");
        assert_eq!(root.as_deref(), Some("file:///Users/me/demo/"));
        assert_eq!(file_root("https://a.test/"), None);
        assert_eq!(file_root("file://"), None);
        let root = root.as_deref();
        assert!(may_navigate("file:///Users/me/demo/b.gif", root));
        assert!(may_navigate("file:///Users/me/demo/sub/c.html", root));
        assert!(!may_navigate("file:///Users/me/secret.txt", root));
        assert!(!may_navigate("file:///Users/me/demo2/a.html", root));
        // 사용자가 연 파일이 없으면(웹 페이지에서) file://로 옮기지 못한다.
        assert!(!may_navigate("file:///Users/me/demo/b.gif", None));
        // Any spelling of the file scheme goes through the same check.
        for url in [
            "FILE:///Users/me/secret.txt",
            "File:///Users/me/demo/../secret.txt",
            "file:/Users/me/demo/b.gif",
            "file:Users/me/demo/b.gif",
            "FILE:/x",
        ] {
            assert!(!may_navigate(url, root), "{url}");
        }
        // 홈 폴더 바로 아래 파일은 그 파일만 연다.
        let home = file_root("file:///Users/me/page.html");
        assert_eq!(home.as_deref(), Some("file:///Users/me/page.html"));
        assert!(!may_navigate("file:///Users/me/.ssh/id_rsa", home.as_deref()));
        assert!(!may_navigate("file:///Users/me/page.html.bak", home.as_deref()));
        assert!(may_navigate("file:///Users/me/page.html?a#b", home.as_deref()));
        assert_eq!(file_root("file:///x.html").as_deref(), Some("file:///x.html"));
    }

    #[test]
    fn navigation_is_deny_by_default() {
        use super::{Frame, may_navigate};
        let top = Frame::default();
        let child = Frame {
            main: false,
            source: Some("https://a.test/page".into()),
            ..Default::default()
        };
        for url in ["https://a.test/", "HTTP://a.test/", "about:blank", "about:srcdoc"] {
            assert!(may_navigate(url, None, &top), "{url}");
        }
        // Frames may load data: and blob:; the top-level document may not load data:.
        assert!(may_navigate("data:text/html,hi", None, &child));
        assert!(!may_navigate("data:text/html,hi", None, &top));
        assert!(may_navigate("blob:https://b.test/1", None, &child));
        // A top-level blob only from a page of the blob's own origin.
        let same = Frame {
            main: true,
            source: Some("https://a.test/x".into()),
            ..Default::default()
        };
        assert!(may_navigate("blob:https://a.test/1", None, &same));
        assert!(!may_navigate("blob:https://b.test/1", None, &same));
        assert!(!may_navigate("blob:https://a.test/1", None, &top));
        // App links, script addresses and unknown schemes.
        for url in [
            "zoommtg://join?x",
            "mailto:a@b.test",
            "javascript:alert(1)",
            "about:config",
            "x-apple.systempreferences:",
            "nocolon",
        ] {
            assert!(!may_navigate(url, None, &top), "{url}");
            assert!(!may_navigate(url, None, &child), "{url}");
        }
    }

    #[test]
    fn a_never_drawn_tab_is_parked_at_a_usable_size() {
        use super::park_size;
        assert_eq!(park_size(None, (900., 700.), (0., 0.), None), (900., 700.));
        assert_eq!(
            park_size(None, (0., 0.), (800., 600.), Some((1400., 900.))),
            (800., 600.)
        );
        assert_eq!(
            park_size(None, (0., 0.), (0., 0.), Some((1400., 900.))),
            (1400., 900.)
        );
        assert_eq!(park_size(None, (0., 0.), (0., 0.), None), (1280., 800.));
    }

    /// `browser device mobile` on a hidden tab: nothing draws it, so its parked page must take the
    /// phone size instead of keeping the pane's width, and the answer reports that width.
    #[test]
    fn hidden_tab_takes_its_device_size() {
        use super::{Device, hidden_page_size, park_size, viewport_width};
        let mobile = hidden_page_size(Device::Mobile, 1., None);
        assert_eq!(mobile, Some((390., 844.)));
        assert_eq!(park_size(mobile, (1435., 900.), (1435., 900.), None), (390., 844.));
        assert_eq!(hidden_page_size(Device::Tv, 1.25, None), Some((2400., 1350.)));
        // `device fit` on a hidden tab goes back to the pane, not the phone size it had.
        let fit = hidden_page_size(Device::Fit, 1., Some((1435., 900.)));
        assert_eq!(park_size(fit, (390., 844.), (1435., 900.), None), (1435., 900.));
        assert_eq!(hidden_page_size(Device::Fit, 1., None), None);
        assert_eq!(hidden_page_size(Device::Fit, 1., Some((0., 0.))), None);
        assert_eq!(park_size(None, (1435., 900.), (1435., 900.), None), (1435., 900.));
        assert_eq!(viewport_width(Device::Mobile, 1435., 1.), Some(390.));
        assert_eq!(viewport_width(Device::Tv, 1435., 1.25), Some(1920.));
        assert_eq!(viewport_width(Device::Fit, 1435., 1.), Some(1435.));
        assert_eq!(viewport_width(Device::Fit, 0., 1.), None);
    }

    #[test]
    fn stale_refs_do_not_reattach_on_another_address() {
        // A ref remembers the address it was taken on and is not re-attached by role and name
        // after the address changed (it could be another item, such as the next row's delete).
        let js = include_str!("browser_runtime.js");
        assert!(js.contains("sig: signature(el), href: location.href"));
        assert!(js.contains("if (entry.href !== location.href) return null;"));
    }

    /// `type` and `press` send the key events of a real keyboard (`tests/browser_keys.js`). "." used to
    /// arrive as Delete. Skipped like `draw_label_layout`.
    #[test]
    fn typed_keys_have_their_own_codes() {
        node_test("browser_keys.js");
    }

    #[test]
    fn lost_drawing_targets_are_not_searched_every_frame() {
        let js = include_str!("browser_runtime.js");
        assert!(js.contains("now - (d.tried || 0) < REFIND_MS"));
        assert!(js.contains(">= MAX_MISSES) d.spec.w === undefined ? drawings.splice(i, 1)"));
    }

    #[test]
    fn a_drawing_is_saved_so_a_new_document_can_find_it_again() {
        use super::saved_drawing;
        use serde_json::json;
        let answer = json!({ "ok": true, "selector": "#main > p:nth-of-type(2)", "rect": { "x": 10, "y": 20, "w": 30, "h": 40 } });
        // A snapshot ref becomes the CSS path and keeps the element's rectangle as a fallback.
        let saved = saved_drawing(&json!({ "shape": "box", "target": "e12", "label": "here", "color": "#f00" }), &answer);
        assert_eq!(saved, json!({ "shape": "box", "target": "#main > p:nth-of-type(2)", "label": "here", "color": "#f00", "x": 10, "y": 20, "w": 30, "h": 40 }));
        // A CSS selector the agent gave is kept as is.
        let saved = saved_drawing(&json!({ "shape": "highlight", "target": "#pw" }), &answer);
        assert_eq!(saved["target"], "#pw");
        // A ref the page could not name keeps only its rectangle; a shape at coordinates is unchanged.
        let saved = saved_drawing(&json!({ "shape": "box", "target": "e3" }), &json!({ "ok": true, "rect": answer["rect"] }));
        assert_eq!(saved, json!({ "shape": "box", "x": 10, "y": 20, "w": 30, "h": 40 }));
        let rect = json!({ "shape": "rect", "x": 1, "y": 2, "w": 3, "h": 4 });
        assert_eq!(saved_drawing(&rect, &json!({ "ok": true })), rect);
    }

    #[test]
    fn drawings_belong_to_one_page() {
        use super::same_page;
        assert!(same_page("https://a.test/x", "https://a.test/x#top"));
        assert!(!same_page("https://a.test/x", "https://a.test/y"));
        assert!(!same_page("https://a.test/x?q=1", "https://a.test/x"));
        let js = include_str!("browser_runtime.js");
        // Restored drawings fall back to their saved rectangle, and the layer never takes clicks.
        assert!(js.contains("redraw: (specs) =>"));
        assert!(js.contains("} else if (spec.target && spec.w === undefined) {"));
        assert!(js.contains("pointer-events:none"));
    }

    /// A hidden tab paints no drawings (they showed over the tab in view) and paints them again
    /// when it is shown. `scripts/check-browser-draw.sh` checks it in the app.
    #[test]
    fn hidden_tabs_hold_their_drawings() {
        assert_eq!(
            super::drawings_shown_script(false),
            "window.__cozzle && window.__cozzle.shown(false)"
        );
        // A Windows checkout may turn the file's line ends into CRLF.
        let js = include_str!("browser_runtime.js").replace("\r\n", "\n");
        assert!(js.contains("if (!drawings.length || !tabShown) {\n      if (svg) svg.remove();"));
        assert!(js.contains("if (spec.hidden !== undefined) tabShown = !spec.hidden;"));
        assert!(js.contains("    shown: (on) => {\n      tabShown = !!on;\n      paint();"));
    }

    /// Runs a script of `tests/` on the runtime.
    fn node_test(script: &str) {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let out = std::process::Command::new("node")
            .arg(root.join("tests").join(script))
            .arg(root.join("src/browser_runtime.js"))
            .output();
        let out = match out {
            Ok(out) => out,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && std::env::var_os("CI").is_none() => {
                eprintln!("{script}: skipped, node not found");
                return;
            }
            Err(e) => panic!("node could not run: {e}"),
        };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }

    /// Draw labels wrap, stay on screen and do not cover each other (`tests/draw_labels.js` runs the
    /// runtime's own layout functions). Long labels used to be one line cut off at the window edge.
    /// It needs Node.js; CI runners have it, so only a local run without it skips.
    #[test]
    fn draw_label_layout() {
        node_test("draw_labels.js");
        let js = include_str!("browser_runtime.js");
        assert!(js.contains("placeLabel(w, h, natural, label.view, taken.filter((r) => r !== box))"));
    }

    #[test]
    fn marks_are_removed_one_by_one_and_say_where_they_are() {
        node_test("draw_marks.js");
    }

    /// A failed Save or Never keeps the bar and shows why; one that worked closes it.
    #[test]
    fn save_bar_stays_with_the_error_when_saving_fails() {
        let offer = || bar("me", &["you"]);
        assert!(offer().answered(Ok(())).is_none());
        let failed = offer();
        let password = failed.password.clone();
        let kept = failed.answered(Err("Keychain said no".into())).unwrap();
        assert_eq!(kept.error.as_deref(), Some("Keychain said no"));
        assert_eq!(kept.username.as_str(), "me");
        assert!(kept.password == password);
        // The name in the field decides between a new login and an update.
        use crate::logins::Offer;
        let named = |username: &str| bar(username, &["you"]).kind();
        assert_eq!((named("me"), named("you"), named("")), (Offer::AddAccount, Offer::Update, Offer::AddAccount));
    }

    #[test]
    fn page_world_messages_only_report_passkeys() {
        use super::{Notice, Source, route};
        let v = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
        let url = "https://a.test/login";
        let key = v(r#"{"kind":"key","key":"enter","cmd":true}"#);
        // A forged key from the page world is dropped; from cozzle's world it is trusted.
        assert!(route(&key, url, true, Source::Page).is_none());
        match route(&key, url, true, Source::Private { trusted: true }) {
            Some(Notice::Key(k)) => assert!(k.trusted && k.cmd && k.key.as_deref() == Some("enter")),
            _ => panic!("key"),
        }
        match route(&key, url, true, Source::Private { trusted: false }) {
            Some(Notice::Key(k)) => assert!(!k.trusted),
            _ => panic!("key"),
        }
        // Focus, login form and user script requests: only cozzle's script, only the top frame.
        for body in [
            r#"{"kind":"focus"}"#,
            r#"{"kind":"loginform","present":true}"#,
            r#"{"kind":"userscripts"}"#,
        ] {
            let value = v(body);
            assert!(route(&value, url, true, Source::Page).is_none(), "{body}");
            let private = Source::Private { trusted: true };
            assert!(route(&value, url, false, private).is_none(), "{body}");
            assert!(route(&value, url, true, private).is_some(), "{body}");
        }
        // The login form origin is the sending frame's, not anything the message says.
        match route(
            &v(r#"{"kind":"loginform","present":true,"origin":"https://b.test"}"#),
            url,
            true,
            Source::Private { trusted: true },
        ) {
            Some(Notice::LoginForm(origin, true)) => assert_eq!(origin, "https://a.test"),
            _ => panic!("loginform"),
        }
        assert!(matches!(
            route(&v(r#"{"kind":"passkey","reason":"agent"}"#), url, false, Source::Page),
            Some(Notice::Passkey(_))
        ));
        // A page may say its tools changed, from any frame; the notice carries nothing else.
        assert!(matches!(
            route(&v(r#"{"kind":"tools","tools":[{"name":"x"}]}"#), url, false, Source::Page),
            Some(Notice::ToolsChanged)
        ));
        assert!(route(&v(r#"{"kind":"other"}"#), url, true, Source::Private { trusted: true }).is_none());
    }

    #[test]
    fn user_scripts_follow_the_page_not_its_first_address() {
        use super::user_script_guard;
        // A single-page app rewrote its address before asking: still the same site.
        assert_eq!(
            user_script_guard("https://a.test/", "https://a.test/home?x").as_deref(),
            Some(r#"location.origin === "https://a.test""#)
        );
        assert_eq!(user_script_guard("https://a.test/", "https://b.test/"), None);
        assert_eq!(user_script_guard("http://a.test/", "https://a.test/"), None);
        assert!(user_script_guard("file:///t/a.html", "file:///t/a.html#x").is_some());
        assert_eq!(user_script_guard("file:///t/a.html", "file:///t/b.html"), None);
    }

    #[test]
    fn page_favicons_and_design_picks_come_only_from_cozzles_top_frame() {
        use super::{Notice, Source, route};
        let png = [
            &b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..],
            &16u32.to_be_bytes(),
            &16u32.to_be_bytes(),
        ]
        .concat();
        // Standard base64 of the 24 header bytes above.
        let favicon = serde_json::json!({"kind": "favicon", "png": "iVBORw0KGgoAAAANSUhEUgAAABAAAAAQ"});
        let trusted = Source::Private { trusted: true };
        match route(&favicon, "https://a.test/x?y", true, trusted) {
            Some(Notice::Favicon(origin, bytes)) => {
                assert_eq!(origin, "https://a.test");
                assert_eq!(bytes, png);
            }
            _ => panic!("favicon"),
        }
        // A page without an origin, or a body that is not a PNG, gives no icon.
        assert!(route(&favicon, "about:blank", true, trusted).is_none());
        let broken = serde_json::json!({"kind": "favicon", "png": "!!"});
        assert!(route(&broken, "https://a.test/", true, trusted).is_none());

        let pick = serde_json::json!({"kind": "design", "pick": {"path": [{"tag": "button", "id": "buy"}]}});
        // The pick's locality follows the frame that sent it.
        match route(&pick, "http://localhost:3000/", true, trusted) {
            Some(Notice::Design(pick)) => assert!(pick.tag == "button" && pick.local),
            _ => panic!("design"),
        }
        match route(&pick, "https://shop.test/", true, trusted) {
            Some(Notice::Design(pick)) => assert!(!pick.local),
            _ => panic!("design"),
        }
        // The shared world (no script worlds) and the page world cannot stage a pick.
        assert!(route(&pick, "http://localhost/", true, Source::Private { trusted: false }).is_none());
        assert!(route(&pick, "http://localhost/", true, Source::Page).is_none());
        // A message without a kind is nothing.
        assert!(route(&serde_json::json!({}), "https://a.test/", true, trusted).is_none());
        // Modifier changes carry no key; an unsigned passkey report names the build.
        match route(&serde_json::json!({"kind": "mods", "shift": true}), "https://a.test/", true, trusted) {
            Some(Notice::Key(k)) => assert!(k.key.is_none() && k.shift && !k.cmd),
            _ => panic!("mods"),
        }
        assert!(matches!(
            route(&serde_json::json!({"kind": "passkey", "reason": "unsigned"}), "https://a.test/", true, Source::Page),
            Some(Notice::Passkey(super::PasskeyBlock::Unsigned))
        ));
    }

    #[test]
    fn devices_round_trip_and_cycle_through_every_size() {
        use super::Device;
        for device in Device::ALL {
            assert_eq!(Device::parse(device.name()), Some(device));
            assert!(!device.label().is_empty() && !device.icon().is_empty());
        }
        assert_eq!(Device::parse("모바일"), Some(Device::Mobile));
        assert_eq!(Device::parse("desktop"), Some(Device::Pc));
        assert_eq!(Device::parse("watch"), None);
        assert_eq!(Device::Fit.size(), None);
        assert_eq!(Device::Mobile.size(), Some((390., 844.)));
        assert_eq!(Device::Tablet.size(), Some((820., 1180.)));
        assert_eq!(Device::Pc.size(), Some((1440., 900.)));
        assert_eq!(Device::Tv.size(), Some((1920., 1080.)));
        // The size button walks every device and wraps around.
        let mut device = Device::Fit;
        let seen: Vec<Device> = (0..Device::ALL.len())
            .map(|_| {
                device = device.next();
                device
            })
            .collect();
        assert_eq!(seen, [Device::Mobile, Device::Tablet, Device::Pc, Device::Tv, Device::Fit]);
    }

    #[test]
    fn downloads_list_the_latest_thirty_with_short_addresses() {
        let saved = std::mem::take(&mut *super::DOWNLOADS.lock().unwrap());
        {
            let mut list = super::DOWNLOADS.lock().unwrap();
            for i in 0..32 {
                list.push(super::Download {
                    url: format!("https://a.test/{i}"),
                    path: format!("/dl/{i}").into(),
                    ok: None,
                });
            }
            list[30].ok = Some(true);
            list[31].ok = Some(false);
            list[31].url = format!("https://a.test/{}", "x".repeat(300));
        }
        let json = super::downloads_json();
        let list = json.as_array().unwrap();
        *super::DOWNLOADS.lock().unwrap() = saved;
        assert_eq!(list.len(), 30);
        // Oldest first, the two oldest dropped.
        assert_eq!(list[0]["url"], "https://a.test/2");
        assert_eq!(list[0]["state"], "downloading");
        assert_eq!(list[28]["state"], "done");
        assert_eq!(list[29]["state"], "failed");
        let long = list[29]["url"].as_str().unwrap();
        assert!(long.ends_with('…') && long.chars().count() == 201, "{long}");
        assert_eq!(list[0]["path"], std::path::Path::new("/dl/2").display().to_string());
    }

    #[test]
    fn passkey_notices_and_page_scripts_name_their_case() {
        use super::PasskeyBlock;
        assert_ne!(PasskeyBlock::Unsigned.message(), PasskeyBlock::Agent.message());
        assert!(!PasskeyBlock::Agent.message().is_empty());
        // A test binary is not signed with the web browser entitlement; other systems leave
        // passkeys to the web view.
        assert_eq!(super::passkeys_available(), !cfg!(target_os = "macos"));
        assert_eq!(
            super::agent_mark_script(true),
            "window.__cozzleAgent && window.__cozzleAgent(true);"
        );
        let js = super::private_script("POSTER");
        assert!(js.contains("POSTER") && !js.contains("__COZZLE_POST__"));
    }

    #[test]
    fn shortcut_badges_show_only_for_the_held_key() {
        let label = crate::i18n::tr("shortcuts.focus_address");
        let (command, option) = crate::shortcuts::modifier_names();
        let badge = |label: &str, modifier| super::key_badge(label, super::ShownHints { modifier, opacity: 1. });
        assert!(badge(label, command).is_some());
        assert!(badge(label, option).is_none());
        assert!(badge("no such action", command).is_none());
    }

    /// WebKit hands script results back as Foundation objects; every kind becomes JSON text.
    #[cfg(target_os = "macos")]
    #[test]
    fn script_results_of_any_kind_become_json() {
        use objc2::msg_send;
        use objc2::rc::Retained;
        use objc2::runtime::{AnyObject, Bool};
        use objc2_foundation::NSString;
        let json = |value: &AnyObject| unsafe { super::js_value_json(value) };
        // SAFETY: plain Foundation class constructors; each returns an owned object.
        unsafe {
            let null: Retained<AnyObject> = msg_send![objc2::class!(NSNull), null];
            assert_eq!(json(&null), "null");
            let text = NSString::from_str("a \"b\"");
            assert_eq!(json(&text), r#""a \"b\"""#);
            let yes: Retained<AnyObject> = msg_send![objc2::class!(NSNumber), numberWithBool: Bool::YES];
            assert_eq!(json(&yes), "true");
            let n: Retained<AnyObject> = msg_send![objc2::class!(NSNumber), numberWithDouble: 2.5f64];
            assert_eq!(json(&n), "2.5");
            let nan: Retained<AnyObject> =
                msg_send![objc2::class!(NSNumber), numberWithDouble: f64::NAN];
            assert_eq!(json(&nan), "null");
            let list: Retained<AnyObject> =
                msg_send![objc2::class!(NSArray), arrayWithObjects: [&*n, &*yes].as_ptr(), count: 2usize];
            assert_eq!(json(&list), "[2.5,true]");
            // An array JSON cannot hold is not described either (a self-holding one would hang).
            let bad: Retained<AnyObject> = msg_send![objc2::class!(NSArray), arrayWithObject: &*nan];
            assert_eq!(json(&bad), r#""[unserializable]""#);
            let dict: Retained<AnyObject> =
                msg_send![objc2::class!(NSDictionary), dictionaryWithObject: &*n, forKey: &*text];
            assert_eq!(json(&dict), r#"{"a \"b\"":2.5}"#);
            // Anything else is its description as a string.
            let date: Retained<AnyObject> =
                msg_send![objc2::class!(NSDate), dateWithTimeIntervalSince1970: 0f64];
            let text: serde_json::Value = serde_json::from_str(&json(&date)).unwrap();
            assert!(text.as_str().unwrap().starts_with("1970-01-01"), "{text}");
        }
    }

    /// Elements outside the page ask whether the press being handled landed on the page.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_press_on_the_page_is_seen_while_it_is_handled() {
        assert!(!super::pressing_page());
        super::PAGE_PRESS.set(true);
        assert!(super::pressing_page());
        super::PAGE_PRESS.set(false);
    }

    /// Lost releases are sent for the button that lost them.
    #[cfg(target_os = "macos")]
    #[test]
    fn synthetic_releases_carry_their_button_number() {
        use objc2::msg_send;
        use objc2::rc::Retained;
        use objc2::runtime::AnyObject;
        let up = |kind: usize| -> Retained<AnyObject> {
            let none: Option<&AnyObject> = None;
            // SAFETY: builds a window-less mouse event, as `release_page_buttons` does.
            unsafe {
                msg_send![
                    objc2::class!(NSEvent),
                    mouseEventWithType: kind,
                    location: objc2_foundation::NSPoint::new(0., 0.),
                    modifierFlags: 0usize,
                    timestamp: 0f64,
                    windowNumber: 0isize,
                    context: none,
                    eventNumber: 0isize,
                    clickCount: 1isize,
                    pressure: 0f32
                ]
            }
        };
        let button = |event: &AnyObject| -> isize { unsafe { msg_send![event, buttonNumber] } };
        let left = up(2);
        let same = super::with_button(left.clone(), 0).unwrap();
        assert!(std::ptr::eq(Retained::as_ptr(&left), Retained::as_ptr(&same)));
        let middle = super::with_button(up(26), 2).unwrap();
        assert_eq!(button(&middle), 2);
        let right = super::with_button(up(4), 1).unwrap();
        assert_eq!(button(&right), 1);
        let back = super::button_event(&left, 25, 3, objc2_foundation::NSPoint::new(0., 0.)).unwrap();
        assert_eq!(button(&back), 3);
    }
}
