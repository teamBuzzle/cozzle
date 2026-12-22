//! 우클릭 메뉴. 화면마다 같은 모양을 쓴다.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::tr;
use crate::theme;

pub type Run<T> = Rc<dyn Fn(&mut T, &mut Window, &mut Context<T>)>;

/// Width of the column for the check mark, the same in every row of a menu that has one.
const CHECK_W: f32 = 14.;
/// Space between a control and the menu that opens below it.
const CONTROL_GAP: f32 = 4.;

pub enum Entry<T> {
    Item {
        label: SharedString,
        /// A choice: whether it is the current one. `None` is an action.
        checked: Option<bool>,
        danger: bool,
        /// 오른쪽에 흐리게 적는 단축키.
        keys: Option<SharedString>,
        /// 흐리게 보이고 누를 수 없다.
        disabled: bool,
        /// 흐린 까닭. 마우스를 올리면 풍선 도움말로 보인다.
        reason: Option<SharedString>,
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
        checked: None,
        danger: false,
        keys: None,
        disabled: false,
        reason: None,
        run: Rc::new(run),
    }
}

/// A muted row that only informs. It cannot be picked.
pub fn info<T>(label: impl Into<SharedString>) -> Entry<T> {
    Entry::Item {
        label: label.into(),
        checked: None,
        danger: false,
        keys: None,
        disabled: true,
        reason: None,
        run: Rc::new(|_: &mut T, _: &mut Window, _: &mut Context<T>| {}),
    }
}

/// Makes the entry one of several choices. `on` marks the current one.
pub fn checked<T>(mut entry: Entry<T>, on: bool) -> Entry<T> {
    if let Entry::Item { checked, .. } = &mut entry {
        *checked = Some(on);
    }
    entry
}

/// 항목 오른쪽에 단축키를 적는다.
pub fn with_keys<T>(entry: Entry<T>, keys: impl Into<SharedString>) -> Entry<T> {
    match entry {
        Entry::Item {
            label,
            checked,
            danger,
            disabled,
            reason,
            run,
            ..
        } => Entry::Item {
            label,
            checked,
            danger,
            keys: Some(keys.into()),
            disabled,
            reason,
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
            checked,
            danger,
            keys,
            run,
            ..
        } => Entry::Item {
            label,
            checked,
            danger,
            keys,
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
            checked: None,
            danger: true,
            keys: None,
            disabled: false,
            reason: None,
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
    /// The corner of the menu that sits at `at`.
    corner: Anchor,
    /// The control a left click opened it from (`CozzleApp::open_control_menu`).
    pub control: Option<ElementId>,
    pub entries: Vec<Entry<T>>,
    /// 화살표로 고른 항목.
    pub selected: Option<usize>,
}

impl<T> Menu<T> {
    pub fn new(at: Point<Pixels>, entries: Vec<Entry<T>>) -> Self {
        Self {
            at,
            corner: Anchor::TopLeft,
            control: None,
            entries,
            selected: None,
        }
    }

    /// A menu directly below `control`, with their right edges in line.
    pub fn below(control: Bounds<Pixels>, entries: Vec<Entry<T>>) -> Self {
        let at = control.bottom_right() + point(px(0.), px(CONTROL_GAP));
        Self {
            corner: Anchor::TopRight,
            ..Self::new(at, entries)
        }
    }

    /// Like `below`, with their left edges in line.
    pub fn below_left(control: Bounds<Pixels>, entries: Vec<Entry<T>>) -> Self {
        Self::new(control.bottom_left() + point(px(0.), px(CONTROL_GAP)), entries)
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

/// Where a control is drawn, and the child of the control that notes it. A menu that opened at the
/// pointer would cover its control and take the second click.
pub fn place_probe() -> (Rc<Cell<Bounds<Pixels>>>, impl IntoElement) {
    let place = Rc::new(Cell::new(Bounds::default()));
    let noted = place.clone();
    let probe = canvas(move |bounds, _, _| noted.set(bounds), |_, _, _, _| {});
    (place, probe.absolute().top_0().left_0().size_full())
}

/// 메뉴를 창 맨 위에 그린다. 항목을 누르면 메뉴를 닫고 실행한다.
/// `close` runs before a picked entry, `press_outside` when a left press lands outside the menu.
/// With `leaving` the menu is closed and only fades out, so it takes no presses.
pub fn render<T: 'static>(
    menu: &Menu<T>,
    leaving: bool,
    close: impl Fn(&mut T, &mut Context<T>) + Clone + 'static,
    press_outside: impl Fn(&mut T, &mut Context<T>) + 'static,
    cx: &Context<T>,
) -> AnyElement {
    let has_checks = menu.entries.iter().any(|e| matches!(e, Entry::Item { checked: Some(_), .. }));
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
                checked,
                danger,
                keys,
                disabled,
                reason,
                run,
            } => {
                let run = run.clone();
                let close = close.clone();
                let disabled = *disabled;
                let picked = menu.selected == Some(i);
                let checked = *checked;
                let text = div().drawn_as(|| format!("menu-label-{i}")).child(label.clone());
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
                    .when_some(checked, |d, on| {
                        d.role(Role::MenuItemRadio).aria_label(label.clone()).aria_toggled(on.into())
                    })
                    .child(if has_checks {
                        let mark = div().w(px(CHECK_W)).flex_shrink_0().when(checked == Some(true), |d| d.child("✓"));
                        div().flex().items_center().gap(px(4.)).child(mark).child(text)
                    } else {
                        text
                    })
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
        .drawn_as(|| "menu".into())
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
                    press_outside(this, cx);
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
    deferred(anchored().anchor(menu.corner).position(menu.at).snap_to_window().child(panel))
        .with_priority(1)
        .into_any_element()
}

/// Lets a test read where an element was drawn (`test_ui::DRAWN`). gpui's `debug_selector` records
/// nothing in release builds, and CI runs the tests in one.
pub(crate) trait DrawnAs: ParentElement + Sized {
    #[cfg(not(test))]
    fn drawn_as(self, _: impl FnOnce() -> String) -> Self {
        self
    }

    #[cfg(test)]
    fn drawn_as(self, name: impl FnOnce() -> String) -> Self {
        let name = name();
        // On paint, which skips hidden elements.
        let note = move |bounds, (), _: &mut Window, _: &mut App| {
            crate::app::test_ui::DRAWN.with_borrow_mut(|drawn| drawn.insert(name, bounds));
        };
        self.child(canvas(|_, _, _| {}, note).absolute().top_0().left_0().size_full())
    }
}

impl<E: ParentElement> DrawnAs for E {}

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
