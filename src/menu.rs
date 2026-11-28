//! 우클릭 메뉴. 화면마다 같은 모양을 쓴다.

use std::rc::Rc;

use gpui_kit::*;

use crate::theme;

type Run<T> = Rc<dyn Fn(&mut T, &mut Window, &mut Context<T>)>;

pub enum Entry<T> {
    Item {
        label: SharedString,
        danger: bool,
        run: Run<T>,
    },
    Separator,
}

pub fn item<T>(
    label: impl Into<SharedString>,
    run: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> Entry<T> {
    Entry::Item {
        label: label.into(),
        danger: false,
        run: Rc::new(run),
    }
}

/// 닫기처럼 무언가를 없애는 항목. 붉게 보인다.
pub fn danger<T>(
    label: impl Into<SharedString>,
    run: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> Entry<T> {
    match item(label, run) {
        Entry::Item { label, run, .. } => Entry::Item {
            label,
            danger: true,
            run,
        },
        separator => separator,
    }
}

pub fn separator<T>() -> Entry<T> {
    Entry::Separator
}

pub struct Menu<T> {
    pub at: Point<Pixels>,
    pub entries: Vec<Entry<T>>,
}

/// 메뉴를 창 맨 위에 그린다. 항목을 누르면 메뉴를 닫고 실행한다.
/// `close`는 메뉴 밖을 눌렀을 때 부른다.
pub fn render<T: 'static>(
    menu: &Menu<T>,
    close: impl Fn(&mut T, &mut Context<T>) + Clone + 'static,
    cx: &Context<T>,
) -> impl IntoElement {
    let outside = close.clone();
    let rows = menu
        .entries
        .iter()
        .enumerate()
        .map(|(i, entry)| match entry {
            Entry::Separator => div()
                .h(px(1.))
                .my(px(4.))
                .mx(px(6.))
                .bg(theme::border())
                .into_any_element(),
            Entry::Item { label, danger, run } => {
                let run = run.clone();
                let close = close.clone();
                div()
                    .id(("menu-item", i))
                    .h(px(26.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(5.))
                    .text_color(if *danger {
                        theme::deleted()
                    } else {
                        theme::text()
                    })
                    .hover(|s| s.bg(theme::accent()).text_color(theme::text()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        close(this, cx);
                        run(this, window, cx);
                        cx.notify();
                    }))
                    .child(label.clone())
                    .into_any_element()
            }
        });
    deferred(
        anchored().position(menu.at).snap_to_window().child(
            div()
                .id("context-menu")
                .occlude()
                // 메뉴를 누른 클릭이 아래에 깔린 줄까지 가지 않게 막는다.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .min_w(px(200.))
                // 글꼴 목록처럼 길면 스크롤한다.
                .max_h(px(420.))
                .overflow_y_scroll()
                .p(px(4.))
                .flex()
                .flex_col()
                .rounded(px(8.))
                .bg(theme::sidebar())
                .border_1()
                .border_color(theme::border())
                .shadow_lg()
                .text_size(px(13.))
                .on_mouse_down_out(cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    // 다른 곳을 우클릭하면 그쪽이 새 메뉴를 연다.
                    if event.button == MouseButton::Left {
                        outside(this, cx);
                        cx.notify();
                    }
                }))
                .children(rows),
        ),
    )
    .with_priority(1)
}

/// 파일 관리자에서 보기. 운영체제마다 부르는 이름이 다르다.
pub fn reveal_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Finder에서 보기"
    } else if cfg!(target_os = "windows") {
        "탐색기에서 보기"
    } else {
        "파일 관리자에서 보기"
    }
}
