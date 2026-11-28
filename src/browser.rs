//! 브라우저 탭: 주소 칸과 뒤로·앞으로·새로 고침, 그 아래 운영체제 웹뷰 한 장.
//!
//! macOS는 WKWebView, Windows는 WebView2, Linux는 WebKitGTK를 쓴다(wry).
//! 탭 하나가 페이지 하나다. 탭 묶음은 Cozzle의 탭 줄이 맡는다.

use gpui_cn::webview::{WebFrame, WebView};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::*;
use smol::channel::unbounded;

use crate::theme;

const BAR_HEIGHT: f32 = 40.;

/// 웹뷰 콜백이 보내는 소식. 콜백 안에서는 상태를 바로 고칠 수 없어 채널로 넘긴다.
enum Notice {
    Url(String),
    Title(String),
}

pub struct Browser {
    view: Entity<WebView>,
    address: Entity<InputState>,
    title: Option<String>,
    shown: bool,
    _pump: Task<()>,
    _address: Subscription,
}

impl Browser {
    /// 빈 페이지 하나로 연다. 운영체제가 웹뷰를 만들지 못하면 그 이유를 돌려준다.
    pub fn open(window: &mut Window, cx: &mut App) -> wry::Result<Entity<Self>> {
        let (notices, inbox) = unbounded();
        let titles = notices.clone();
        let builder = wry::WebViewBuilder::new()
            .with_url("about:blank")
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
        let address_sub = cx.subscribe(&address, |this: &mut Self, input, event, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let url = address_to_url(&input.read(cx).value());
                this.view.update(cx, |view, _| view.load_url(&url));
            }
        });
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
            title: None,
            shown: true,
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

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// 다른 탭을 보는 동안 운영체제 웹뷰를 숨긴다. 숨기지 않으면 다른 탭 위에 남는다.
    pub fn set_shown(&mut self, shown: bool, cx: &App) {
        if self.shown != shown {
            self.shown = shown;
            self.view.read(cx).set_visible(shown).ok();
        }
    }
}

impl Render for Browser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let button = |id: &'static str, name: &'static str| {
            div()
                .id(id)
                .size(px(28.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .hover(|s| s.bg(theme::selection()))
                .child(
                    svg()
                        .path(format!("icons/{name}.svg"))
                        .size(px(15.))
                        .text_color(theme::text_secondary()),
                )
        };
        div()
            .size_full()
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
                    .child(button("browser-back", "arrow-left").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.view.update(cx, |view, _| view.back().ok());
                        },
                    )))
                    .child(
                        button("browser-forward", "arrow-right").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.view.update(cx, |view, _| view.forward().ok());
                            },
                        )),
                    )
                    .child(
                        button("browser-reload", "rotate-cw")
                            .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
                    )
                    .child(div().flex_1().ml(px(6.)).child(Input::new(&self.address))),
            )
            .child(
                WebFrame::new("browser-page")
                    .webview(self.view.clone())
                    .flex_1()
                    .min_h(px(0.)),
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
    use super::address_to_url;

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
