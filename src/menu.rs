//! 우클릭 메뉴. 화면마다 같은 모양을 쓴다.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::tr;
use crate::theme;

pub type Run<T> = Rc<dyn Fn(&mut T, &mut Window, &mut Context<T>)>;

pub enum Entry<T> {
    Item {
        label: SharedString,
        danger: bool,
        /// 오른쪽에 흐리게 적는 단축키.
        keys: Option<SharedString>,
        /// 흐리게 보이고 누를 수 없다.
        disabled: bool,
        /// 흐린 까닭. 마우스를 올리면 풍선 도움말로 보인다.
        reason: Option<SharedString>,
        /// A state dot before the label, for an info row such as a tab's agent.
        dot: Option<Rgba>,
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
        keys: None,
        disabled: false,
        reason: None,
        dot: None,
        run: Rc::new(run),
    }
}

/// A muted row that only informs, with an optional state dot. It cannot be picked.
pub fn info<T>(label: impl Into<SharedString>, dot: Option<Rgba>) -> Entry<T> {
    Entry::Item {
        label: label.into(),
        danger: false,
        keys: None,
        disabled: true,
        reason: None,
        dot,
        run: Rc::new(|_: &mut T, _: &mut Window, _: &mut Context<T>| {}),
    }
}

/// 항목 오른쪽에 단축키를 적는다.
pub fn with_keys<T>(entry: Entry<T>, keys: impl Into<SharedString>) -> Entry<T> {
    match entry {
        Entry::Item {
            label,
            danger,
            disabled,
            reason,
            dot,
            run,
            ..
        } => Entry::Item {
            label,
            danger,
            keys: Some(keys.into()),
            disabled,
            reason,
            dot,
            run,
        },
        separator => separator,
    }
}

/// `off`면 흐리게 두고 누를 수 없게 한다.
pub fn disabled_if<T>(entry: Entry<T>, off: bool) -> Entry<T> {
    disabled_for(entry, off.then_some(""))
}

/// 까닭이 있으면 흐리게 두고, 마우스를 올리면 그 까닭을 보인다. 빈 글이면 까닭 없이 흐리게만 둔다.
pub fn disabled_for<T>(entry: Entry<T>, reason: Option<&str>) -> Entry<T> {
    match entry {
        Entry::Item {
            label,
            danger,
            keys,
            dot,
            run,
            ..
        } => Entry::Item {
            label,
            danger,
            keys,
            dot,
            disabled: reason.is_some(),
            reason: reason
                .filter(|r| !r.is_empty())
                .map(|r| SharedString::from(r.to_owned())),
            run,
        },
        separator => separator,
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
            keys: None,
            disabled: false,
            reason: None,
            dot: None,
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
    /// 화살표로 고른 항목.
    pub selected: Option<usize>,
}

impl<T> Menu<T> {
    pub fn new(at: Point<Pixels>, entries: Vec<Entry<T>>) -> Self {
        Self {
            at,
            entries,
            selected: None,
        }
    }

    /// 화살표로 누를 수 있는 다음(또는 앞) 항목으로 옮긴다. 끝에서는 반대쪽으로 돈다.
    pub fn step(&mut self, down: bool) {
        let live: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                matches!(
                    e,
                    Entry::Item {
                        disabled: false,
                        ..
                    }
                )
            })
            .map(|(i, _)| i)
            .collect();
        if live.is_empty() {
            return;
        }
        let at = self
            .selected
            .and_then(|s| live.iter().position(|&i| i == s));
        let next = match (at, down) {
            (None, true) => 0,
            (None, false) => live.len() - 1,
            (Some(p), true) => (p + 1) % live.len(),
            (Some(p), false) => (p + live.len() - 1) % live.len(),
        };
        self.selected = Some(live[next]);
    }

    /// Enter로 누를 항목.
    pub fn chosen(&self) -> Option<Run<T>> {
        match self.entries.get(self.selected?)? {
            Entry::Item {
                disabled: false,
                run,
                ..
            } => Some(run.clone()),
            _ => None,
        }
    }
}

/// 메뉴를 창 맨 위에 그린다. 항목을 누르면 메뉴를 닫고 실행한다.
/// `close`는 메뉴 밖을 눌렀을 때 부른다. `leaving`이면 이미 닫힌 메뉴가 흐려지는 모습이라
/// 누름을 받지 않는다.
pub fn render<T: 'static>(
    menu: &Menu<T>,
    leaving: bool,
    close: impl Fn(&mut T, &mut Context<T>) + Clone + 'static,
    cx: &Context<T>,
) -> AnyElement {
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
            Entry::Item {
                label,
                danger,
                keys,
                disabled,
                reason,
                dot,
                run,
            } => {
                let run = run.clone();
                let close = close.clone();
                let disabled = *disabled;
                let picked = menu.selected == Some(i);
                div()
                    .id(("menu-item", i))
                    .h(px(24.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(24.))
                    .rounded(px(5.))
                    .text_color(if disabled {
                        theme::text_muted()
                    } else if *danger {
                        theme::deleted()
                    } else {
                        theme::text()
                    })
                    .relative()
                    .when(picked, |d| d.bg(theme::accent()).text_color(theme::text()))
                    .when(!disabled, |d| {
                        d.child(crate::motion::hover_fill(theme::accent(), 5.))
                            .hover(|s| s.text_color(theme::text()))
                    })
                    .when_some(reason.clone().filter(|_| !leaving), |d, reason| {
                        d.tooltip(move |_, cx| cx.new(|_| crate::app::Tip(reason.clone())).into())
                    })
                    .when(!leaving && !disabled, |d| {
                        d.on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            close(this, cx);
                            run(this, window, cx);
                            cx.notify();
                        }))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .children(dot.map(|c| div().size(px(6.)).rounded_full().bg(c)))
                            .child(label.clone()),
                    )
                    .children(keys.clone().map(|keys| {
                        div()
                            .flex_shrink_0()
                            .text_color(theme::text_muted())
                            .child(keys)
                    }))
                    .into_any_element()
            }
        });
    let panel = div()
        .id(if leaving {
            "context-menu-out"
        } else {
            "context-menu"
        })
        .when(!leaving, |d| {
            d.occlude()
                // 메뉴를 누른 클릭이 아래에 깔린 줄까지 가지 않게 막는다.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        })
        .min_w(px(200.))
        // 글꼴 목록처럼 길면 스크롤한다.
        .max_h(px(420.))
        .overflow_y_scroll()
        .p(px(4.))
        .flex()
        .flex_col()
        .rounded(px(theme::RADIUS_MENU))
        .bg(theme::popover())
        .border_1()
        .border_color(theme::border())
        .shadow_lg()
        .text_size(px(theme::TEXT))
        .when(!leaving, |d| {
            d.on_mouse_down_out(cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                // 다른 곳을 우클릭하면 그쪽이 새 메뉴를 연다.
                if event.button == MouseButton::Left {
                    outside(this, cx);
                    cx.notify();
                }
            }))
        })
        .children(rows);
    // 여는 자리마다 새로 움직인다.
    let place = (f32::from(menu.at.x) as usize) << 16 | f32::from(menu.at.y) as usize;
    let panel = if leaving {
        crate::motion::fade_out(panel, ("menu-out", place)).into_any_element()
    } else {
        crate::motion::drop_in(panel, ("menu-in", place)).into_any_element()
    };
    deferred(anchored().position(menu.at).snap_to_window().child(panel))
        .with_priority(1)
        .into_any_element()
}

/// 파일 관리자에서 보기. 운영체제마다 부르는 이름이 다르다.
pub fn reveal_label() -> &'static str {
    if cfg!(target_os = "macos") {
        tr("menu.reveal.finder")
    } else if cfg!(target_os = "windows") {
        tr("menu.reveal.explorer")
    } else {
        tr("menu.reveal.file_manager")
    }
}

#[cfg(test)]
mod tests {
    // `gpui_kit::*`의 `test` 매크로가 `#[test]`를 가리지 않게 하나씩 가져온다.
    use super::{Entry, Menu, disabled_for, disabled_if, item, separator};
    use gpui_kit::{point, px};

    #[test]
    fn arrows_skip_separators_and_disabled() {
        let entries: Vec<Entry<()>> = vec![
            item("a", |_, _, _| {}),
            separator(),
            disabled_if(item("b", |_, _, _| {}), true),
            item("c", |_, _, _| {}),
        ];
        let mut menu = Menu::new(point(px(0.), px(0.)), entries);
        menu.step(true);
        assert_eq!(menu.selected, Some(0));
        menu.step(true);
        assert_eq!(menu.selected, Some(3));
        menu.step(true);
        assert_eq!(menu.selected, Some(0));
        menu.step(false);
        assert_eq!(menu.selected, Some(3));
        assert!(menu.chosen().is_some());
    }

    #[test]
    fn disabled_items_carry_their_reason() {
        let reason = |e: Entry<()>| match e {
            Entry::Item {
                disabled, reason, ..
            } => (disabled, reason.map(|r| r.to_string())),
            Entry::Separator => unreachable!(),
        };
        assert_eq!(
            reason(disabled_for(item("a", |_, _, _| {}), Some("no remote"))),
            (true, Some("no remote".into()))
        );
        assert_eq!(
            reason(disabled_for(item("a", |_, _, _| {}), None)),
            (false, None)
        );
        assert_eq!(
            reason(disabled_if(item("a", |_, _, _| {}), true)),
            (true, None)
        );
    }
}
