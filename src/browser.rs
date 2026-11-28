//! 브라우저 탭: 주소 칸, 뒤로·앞으로·새로 고침, 화면 크기, 그 아래 운영체제 웹뷰 한 장.
//!
//! macOS는 WKWebView, Windows는 WebView2, Linux는 WebKitGTK를 쓴다(wry).
//! 탭 하나가 페이지 하나다. 탭 묶음은 Cozzle의 탭 줄이 맡는다.

use std::cell::Cell;
use std::rc::Rc;

use gpui_cn::webview::{WebFrame, WebView};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use smol::channel::unbounded;

use crate::{shortcuts, theme};

const BAR_HEIGHT: f32 = 40.;

/// 페이지를 누르면 Cozzle에 알린다. 운영체제 웹뷰를 누르면 gpui는 클릭을 받지 못해
/// 주소 칸이 포커스를 쥔 채로 남기 때문이다.
const FOCUS_SCRIPT: &str =
    "document.addEventListener('mousedown', () => window.ipc.postMessage('focus'), true);";

/// 웹뷰 콜백이 보내는 소식. 콜백 안에서는 상태를 바로 고칠 수 없어 채널로 넘긴다.
enum Notice {
    Url(String),
    Title(String),
    PageFocused,
    Key(PageKey),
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
}

impl EventEmitter<PageKey> for Browser {}

fn page_key(body: &str) -> Option<PageKey> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let flag = |name: &str| value[name].as_bool().unwrap_or(false);
    Some(PageKey {
        key: (value["kind"] == "key")
            .then(|| value["key"].as_str().map(str::to_owned))
            .flatten(),
        cmd: flag("cmd"),
        shift: flag("shift"),
        alt: flag("alt"),
        ctrl: flag("ctrl"),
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
            Device::Fit => "맞춤",
            Device::Mobile => "모바일 390×844",
            Device::Tablet => "태블릿 820×1180",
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

pub struct Browser {
    view: Entity<WebView>,
    address: Entity<InputState>,
    focus: FocusHandle,
    title: Option<String>,
    shown: bool,
    device: Device,
    device_menu: bool,
    /// 지난번에 그린 페이지 칸 크기. 기기 크기를 맞출 때 쓴다.
    area: Rc<Cell<(f32, f32)>>,
    zoom: f64,
    /// ⌘를 누르고 있어 버튼 위에 키를 보일지.
    /// 오래 누르고 있는 보조 키. 그 키를 쓰는 버튼에 단축키를 보인다.
    hints: Option<&'static str>,
    _pump: Task<()>,
    _address: Subscription,
}

impl Browser {
    /// 빈 페이지 하나로 연다. 운영체제가 웹뷰를 만들지 못하면 그 이유를 돌려준다.
    pub fn open(window: &mut Window, cx: &mut App) -> wry::Result<Entity<Self>> {
        let (notices, inbox) = unbounded();
        let titles = notices.clone();
        let clicks = notices.clone();
        let builder = wry::WebViewBuilder::new()
            .with_url("about:blank")
            .with_initialization_script(format!(
                "{FOCUS_SCRIPT}\n{}",
                include_str!("browser_runtime.js")
            ))
            .with_ipc_handler(move |request| {
                let body = request.body();
                if body == "focus" {
                    clicks.try_send(Notice::PageFocused).ok();
                } else if let Some(key) = page_key(body) {
                    clicks.try_send(Notice::Key(key)).ok();
                }
            })
            .with_navigation_handler(move |url| {
                if !is_browsable(&url) {
                    return false;
                }
                notices.try_send(Notice::Url(url)).ok();
                true
            })
            .with_document_title_changed_handler(move |title| {
                titles.try_send(Notice::Title(title)).ok();
            })
            // 새 창을 여는 링크는 같은 탭에서 연다.
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Allow);
        let view = WebView::build(builder, window, cx)?;
        let view = cx.new(|_| view);
        Ok(cx.new(|cx| Self::create(view, inbox, window, cx)))
    }

    fn create(
        view: Entity<WebView>,
        inbox: smol::channel::Receiver<Notice>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let address = cx
            .new(|cx| InputState::new(window, cx).placeholder("주소나 검색어 (localhost:3000 등)"));
        let address_sub = cx.subscribe_in(
            &address,
            window,
            |this: &mut Self, input, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let url = address_to_url(&input.read(cx).value());
                    this.view.update(cx, |view, _| view.load_url(&url));
                    // 주소를 연 뒤에는 입력 칸에서 빠져나와 페이지를 본다.
                    this.focus.focus(window, cx);
                }
            },
        );
        let pump = cx.spawn_in(window, async move |this, cx| {
            while let Ok(notice) = inbox.recv().await {
                let applied = this.update_in(cx, |this, window, cx| {
                    match notice {
                        Notice::Url(url) => {
                            let editing = this.address.read(cx).focus_handle(cx).is_focused(window);
                            if !editing {
                                this.address
                                    .update(cx, |input, cx| input.set_value(url, window, cx));
                            }
                        }
                        Notice::Title(title) => {
                            this.title = Some(title).filter(|t| !t.trim().is_empty());
                        }
                        Notice::Key(key) => cx.emit(key),
                        Notice::PageFocused => {
                            this.device_menu = false;
                            this.focus.focus(window, cx);
                        }
                    }
                    cx.notify();
                });
                if applied.is_err() {
                    break;
                }
            }
        });

        let focus = address.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        Self {
            view,
            address,
            focus: cx.focus_handle(),
            title: None,
            shown: true,
            device: Device::Fit,
            device_menu: false,
            area: Rc::new(Cell::new((0., 0.))),
            zoom: 1.,
            hints: None,
            _pump: pump,
            _address: address_sub,
        }
    }

    pub fn address_focus(&self, cx: &App) -> FocusHandle {
        self.address.read(cx).focus_handle(cx)
    }

    pub fn reload(&self, cx: &App) {
        self.view.read(cx).raw().reload().ok();
    }

    /// 페이지에서 JavaScript를 돌리고 결과(JSON 글)를 받는다.
    pub fn eval(&self, js: &str, cx: &App) -> smol::channel::Receiver<String> {
        let (sender, receiver) = smol::channel::bounded(1);
        let sent = self
            .view
            .read(cx)
            .raw()
            .evaluate_script_with_callback(js, move |result| {
                sender.try_send(result).ok();
            });
        if let Err(error) = sent {
            let (sender, failed) = smol::channel::bounded(1);
            sender
                .try_send(serde_json::json!({ "error": error.to_string() }).to_string())
                .ok();
            return failed;
        }
        receiver
    }

    pub fn navigate(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let url = address_to_url(url);
        self.view.update(cx, |view, _| view.load_url(&url));
        self.address
            .update(cx, |input, cx| input.set_value(url, window, cx));
    }

    pub fn url(&self, cx: &App) -> String {
        self.view.read(cx).raw().url().unwrap_or_default()
    }

    pub fn device(&self) -> Device {
        self.device
    }

    pub fn open_devtools(&self, cx: &App) {
        self.view.read(cx).raw().open_devtools();
    }

    /// 지금 페이지 주소에 붙는 쿠키. HttpOnly 쿠키도 포함한다.
    pub fn cookies(&self, cx: &App) -> serde_json::Value {
        let url = self.url(cx);
        let cookies = self
            .view
            .read(cx)
            .raw()
            .cookies_for_url(&url)
            .unwrap_or_default();
        serde_json::Value::Array(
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
        )
    }

    pub fn back(&self, cx: &mut App) {
        self.view.update(cx, |view, _| view.back().ok());
    }

    pub fn forward(&self, cx: &mut App) {
        self.view.update(cx, |view, _| view.forward().ok());
    }

    pub fn set_device(&mut self, device: Device, cx: &mut Context<Self>) {
        self.device = device;
        self.device_menu = false;
        cx.notify();
    }

    pub fn cycle_device(&mut self, cx: &mut Context<Self>) {
        self.set_device(self.device.next(), cx);
    }

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub fn set_hints(&mut self, hints: Option<&'static str>, cx: &mut Context<Self>) {
        if self.hints != hints {
            self.hints = hints;
            cx.notify();
        }
    }

    /// 다른 탭을 보는 동안 운영체제 웹뷰를 숨긴다. 숨기지 않으면 다른 탭 위에 남는다.
    pub fn set_shown(&mut self, shown: bool, cx: &App) {
        if self.shown != shown {
            self.shown = shown;
            self.view.read(cx).set_visible(shown).ok();
        }
    }

    /// 기기 크기에 맞춰 페이지 배율을 바꾼다. CSS 너비가 기기 너비가 되도록 줄인다.
    fn apply_zoom(&mut self, zoom: f64, cx: &App) {
        if (self.zoom - zoom).abs() > 0.001 {
            self.zoom = zoom;
            self.view.read(cx).set_zoom(zoom).ok();
        }
    }
}

/// 버튼 위에 단축키를 띄우는 작은 이름표.
fn key_badge(label: &str, held: Option<&str>) -> Option<Div> {
    shortcuts::held_hint(label, held?).map(|keys| {
        div()
            .whitespace_nowrap()
            .absolute()
            .top(px(1.))
            .right(px(1.))
            .px(px(4.))
            .rounded(px(4.))
            .bg(theme::accent())
            .text_color(theme::text())
            .text_size(px(10.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(keys)
    })
}

impl Render for Browser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hints = self.hints;
        let button = |id: &'static str, name: &'static str, label: &'static str| {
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
                .children(key_badge(label, hints))
        };

        // 기기 크기면 페이지 칸 안에 맞춰 줄이고 가운데 둔다.
        let (area_w, area_h) = self.area.get();
        let frame = match self.device.size() {
            Some(device) if area_w > 0. => {
                let (scale, w, h) = fit(device, (area_w, area_h));
                self.apply_zoom(scale as f64, cx);
                WebFrame::new("browser-page")
                    .webview(self.view.clone())
                    .w(px(w))
                    .h(px(h))
            }
            _ => {
                self.apply_zoom(1., cx);
                WebFrame::new("browser-page")
                    .webview(self.view.clone())
                    .size_full()
            }
        };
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

        // 기기 고르기는 주소 줄 안에 펼친다. 페이지 위에 띄우면 운영체제 웹뷰가 덮어 버린다.
        let device_choices = self.device_menu.then(|| {
            div()
                .flex()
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

        div()
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            .flex_col()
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
                        button("browser-back", "arrow-left", "브라우저 뒤로")
                            .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
                    )
                    .child(
                        button("browser-forward", "arrow-right", "브라우저 앞으로")
                            .on_click(cx.listener(|this, _, _, cx| this.forward(cx))),
                    )
                    .child(
                        button("browser-reload", "rotate-cw", "브라우저 새로 고침")
                            .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
                    )
                    .when(!self.device_menu, |bar| {
                        bar.child(
                            div()
                                .flex_1()
                                .relative()
                                .mx(px(6.))
                                .child(Input::new(&self.address))
                                .children(key_badge("브라우저 주소 칸", hints)),
                        )
                    })
                    .when(self.device_menu, |bar| {
                        bar.child(
                            div()
                                .flex_1()
                                .flex()
                                .justify_center()
                                .children(device_choices),
                        )
                    })
                    .child(
                        button(
                            "browser-device",
                            self.device.icon(),
                            "브라우저 화면 크기 바꾸기",
                        )
                        .when(self.device != Device::Fit, |b| b.bg(theme::selection()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.device_menu = !this.device_menu;
                            cx.notify();
                        })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(self.device != Device::Fit, |d| d.bg(theme::tab_strip()))
                    .child(measure)
                    .child(frame),
            )
    }
}

fn is_browsable(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://") || lower == "about:blank"
}

/// 주소 칸에 적은 글을 주소로 바꾼다.
/// `localhost:3000`·IP는 http, 점이 든 낱말은 https, 나머지는 검색.
fn address_to_url(text: &str) -> String {
    let text = text.trim();
    let one_word = !text.contains(char::is_whitespace);
    let host = text.split(['/', '?', '#']).next().unwrap_or_default();
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    let local = name == "localhost" || name.parse::<std::net::Ipv4Addr>().is_ok();
    if is_browsable(text) {
        text.to_owned()
    } else if one_word && local {
        format!("http://{text}")
    } else if one_word && !text.contains(':') && text.contains('.') {
        format!("https://{text}")
    } else {
        let query: String = text
            .bytes()
            .map(|byte| match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    char::from(byte).to_string()
                }
                b' ' => "+".to_owned(),
                _ => format!("%{byte:02X}"),
            })
            .collect();
        format!("https://www.google.com/search?q={query}")
    }
}

#[cfg(test)]
mod tests {
    use super::{address_to_url, fit};

    #[test]
    fn fits_devices_without_growing() {
        assert_eq!(fit((390., 844.), (1000., 1000.)), (1., 390., 844.));
        let (scale, w, h) = fit((1920., 1080.), (960., 1080.));
        assert_eq!((scale, w, h), (0.5, 960., 540.));
    }

    #[test]
    fn turns_text_into_addresses() {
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
    }
}
