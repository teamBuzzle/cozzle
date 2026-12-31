//! 설정 화면: 왼쪽 분류 막대, 맨 위 찾기 칸, 저장 범위 분절 컨트롤, 분류별 묶음 카드.
//! 줄은 모두 왼쪽 이름·오른쪽 컨트롤 한 모양이고, 드물게 쓰는 것은 "고급" 아래 접어 둔다.
//! 어느 분류에 어떤 줄이 있는지는 `SECTIONS` 한 표에 두어 찾기와 화면이 같은 목록을 쓴다.

use std::collections::HashMap;

use super::*;
use crate::settings::{Removals, VaultLock};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum SettingsTab {
    General,
    Agent,
    Terminal,
    Browser,
    Language,
    Extensions,
    Shortcuts,
    Permissions,
}

impl SettingsTab {
    pub(super) const ALL: [SettingsTab; 8] = [
        SettingsTab::General,
        SettingsTab::Agent,
        SettingsTab::Terminal,
        SettingsTab::Browser,
        SettingsTab::Language,
        SettingsTab::Extensions,
        SettingsTab::Shortcuts,
        SettingsTab::Permissions,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            SettingsTab::General => tr("app.settings_tab.general"),
            SettingsTab::Agent => tr("app.settings_tab.agent"),
            SettingsTab::Terminal => tr("app.settings_tab.terminal"),
            SettingsTab::Browser => tr("app.settings_tab.browser"),
            SettingsTab::Language => tr("app.settings_tab.language_servers"),
            SettingsTab::Extensions => tr("app.settings_tab.extensions"),
            SettingsTab::Shortcuts => tr("app.settings_tab.shortcuts"),
            SettingsTab::Permissions => tr("app.settings_tab.permissions"),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            SettingsTab::General => "sliders-horizontal",
            SettingsTab::Agent => "bot",
            SettingsTab::Terminal => "square-terminal",
            SettingsTab::Browser => "globe",
            SettingsTab::Language => "braces",
            SettingsTab::Extensions => "puzzle",
            SettingsTab::Shortcuts => "keyboard",
            SettingsTab::Permissions => "shield",
        }
    }

    /// 설정 파일 값을 다루는 분류. 나머지는 저장 범위가 없어 범위 컨트롤을 보이지 않는다.
    fn has_scope(self) -> bool {
        SECTIONS.iter().any(|s| s.tab == self)
    }
}

/// 묶음 카드 하나. `title`이 없으면 제목 없이 두고, `advanced`면 "고급" 아래 접어 둔다.
struct Section {
    tab: SettingsTab,
    title: Option<&'static str>,
    advanced: bool,
    /// (settings.json 키, 이름의 번역 키). 키는 찾기에도 쓴다.
    rows: &'static [(&'static str, &'static str)],
}

/// 설정 값이 아닌 동작 줄. 범위 표시를 붙이지 않는다.
const NOTIFY_TEST: &str = "notifyTest";
const LOGINS: &str = "logins";
const SSH_LOGINS: &str = "sshLogins";
const SITE_DATA: &str = "siteData";
const CHROMIUM: &str = "chromiumEngine";
const CODEX_SKILL: &str = "codexSkill";
const GEMINI_EXTENSION: &str = "geminiExtension";
const AGENTS: &str = "agents";
const ACTIONS: [&str; 8] = [
    NOTIFY_TEST,
    LOGINS,
    SSH_LOGINS,
    SITE_DATA,
    CHROMIUM,
    CODEX_SKILL,
    GEMINI_EXTENSION,
    AGENTS,
];

const SECTIONS: &[Section] = &[
    Section {
        tab: SettingsTab::General,
        title: None,
        advanced: false,
        rows: &[
            ("language", "settings.language"),
            ("usageDisplay", "app.settings.usage_display"),
            ("updateCheck", "app.settings.update_check"),
            ("updateHour", "app.settings.update_hour"),
        ],
    },
    Section {
        tab: SettingsTab::General,
        title: Some("app.settings.notifications"),
        advanced: false,
        rows: &[
            ("systemNotifications", "app.settings.system_notifications"),
            ("notifyNeedsInput", "app.settings.notify_needs_input"),
            ("notifyTurnDone", "app.settings.notify_turn_done"),
            ("notifyFailed", "app.settings.notify_failed"),
            ("notificationSound", "app.settings.notification_sound"),
            ("notificationGrouping", "app.settings.notification_grouping"),
            (NOTIFY_TEST, "app.settings.notify_test"),
        ],
    },
    Section {
        tab: SettingsTab::General,
        title: Some("app.settings.editor"),
        advanced: false,
        rows: &[
            ("editorInlineBlame", "app.settings.inline_blame"),
            ("editorInlineProblems", "app.settings.inline_problems"),
            ("editorFormatOnSave", "app.settings.format_on_save"),
            ("editorVimMode", "app.settings.vim_mode"),
            ("editorAgent", "app.settings.editor_agent"),
        ],
    },
    Section {
        tab: SettingsTab::Agent,
        title: None,
        advanced: false,
        rows: &[
            ("bypassPermissions", "app.settings.bypass"),
            ("bypassAutoAllow", "app.settings.bypass_auto_allow"),
            ("bypassRemovals", "app.settings.bypass_removals"),
            ("keepAwake", "app.settings.keep_awake"),
            ("auditLog", "app.settings.audit_log"),
            (CODEX_SKILL, "app.settings.codex_skill"),
            (GEMINI_EXTENSION, "app.settings.gemini_extension"),
        ],
    },
    Section {
        tab: SettingsTab::Agent,
        title: Some("app.settings.agent_rules"),
        advanced: false,
        rows: &[
            ("agentRules", "app.settings.agent_rules_all"),
            ("workspaceAgentRules", "app.settings.agent_rules_workspace"),
        ],
    },
    Section {
        tab: SettingsTab::Agent,
        title: Some("app.settings.agents"),
        advanced: false,
        rows: &[(AGENTS, "app.settings.agents")],
    },
    Section {
        tab: SettingsTab::Agent,
        title: Some("app.settings.containers"),
        advanced: true,
        rows: &[
            ("containerImage", "app.settings.container_image"),
            ("containerNetwork", "app.settings.container_network"),
        ],
    },
    Section {
        tab: SettingsTab::Terminal,
        title: None,
        advanced: false,
        rows: &[(
            "terminalFollowGhostty",
            "app.terminal_settings.ghostty_follow",
        )],
    },
    Section {
        tab: SettingsTab::Terminal,
        title: Some("app.terminal_settings.font"),
        advanced: false,
        rows: &[
            ("terminalFont", "app.terminal_settings.font"),
            ("terminalFontSize", "app.terminal_settings.font_size"),
            ("terminalFontWeight", "app.terminal_settings.font_weight"),
            ("terminalLineHeight", "app.terminal_settings.line_height"),
        ],
    },
    Section {
        tab: SettingsTab::Terminal,
        title: Some("app.terminal_settings.appearance"),
        advanced: false,
        rows: &[
            ("terminalTheme", "app.terminal_settings.theme"),
            ("terminalCursor", "app.terminal_settings.cursor_shape"),
            ("terminalCursorBlink", "app.terminal_settings.cursor_blink"),
        ],
    },
    Section {
        tab: SettingsTab::Terminal,
        title: Some("app.terminal_settings.behavior"),
        advanced: false,
        rows: &[
            (
                "terminalCopyOnSelect",
                "app.terminal_settings.copy_on_select",
            ),
            (
                "terminalPasteWarning",
                "app.terminal_settings.paste_warning",
            ),
            (
                "terminalConfirmClose",
                "app.terminal_settings.confirm_close",
            ),
            ("terminalStartDir", "app.terminal_settings.start_dir"),
            ("terminalBell", "app.terminal_settings.bell"),
            (
                "terminalScrollMultiplier",
                "app.terminal_settings.scroll_speed",
            ),
        ],
    },
    // Its own title and Add button, like the browser logins.
    Section {
        tab: SettingsTab::Terminal,
        title: None,
        advanced: false,
        rows: &[(SSH_LOGINS, "ssh.title")],
    },
    Section {
        tab: SettingsTab::Terminal,
        title: Some("app.terminal_settings.shell"),
        advanced: true,
        rows: &[
            ("terminalShell", "app.terminal_settings.shell"),
            ("terminalShellArgs", "app.terminal_settings.shell_args"),
            ("terminalScrollback", "app.terminal_settings.scrollback"),
        ],
    },
    Section {
        tab: SettingsTab::Browser,
        title: None,
        advanced: false,
        rows: &[
            ("browser.searchEngine", "app.browser_settings.search_engine"),
            ("browser.startPage", "app.browser_settings.start_page"),
            ("browser.device", "app.browser_settings.device"),
            ("browser.zoom", "app.browser_settings.zoom"),
            (
                "browser.externalLinks",
                "app.browser_settings.external_links",
            ),
            ("browser.engine", "app.browser_settings.engine"),
            (CHROMIUM, "chromium.title"),
        ],
    },
    // 저장된 로그인 목록은 자기 제목("로그인"과 추가 단추)을 갖고 있어 묶음 제목을 따로 두지 않는다.
    Section {
        tab: SettingsTab::Browser,
        title: None,
        advanced: false,
        rows: &[
            (LOGINS, "logins.title"),
            (
                "browser.agentLoginConfirm",
                "app.browser_settings.agent_login_confirm",
            ),
            ("browser.loginVaultLock", "logins.vault.auto_lock"),
        ],
    },
    Section {
        tab: SettingsTab::Browser,
        title: Some("app.site_data.title"),
        advanced: true,
        rows: &[(SITE_DATA, "app.site_data.title")],
    },
    Section {
        tab: SettingsTab::Browser,
        title: None,
        advanced: true,
        rows: &[(
            "browserSafeRendering",
            "app.browser_settings.safe_rendering",
        )],
    },
];

/// The name the Settings screen shows for `key`.
pub(super) fn title_of(key: &str) -> Option<&'static str> {
    SECTIONS.iter().flat_map(|s| s.rows).find(|(k, _)| *k == key).map(|(_, title)| tr(title))
}

/// 찾는 말에 맞는 설정 줄: 화면 이름이나 settings.json 키에 그 말이 들어 있으면(대소문자 무시).
fn matching(query: &str) -> Vec<(SettingsTab, &'static str, &'static str)> {
    let query = query.to_lowercase();
    SECTIONS
        .iter()
        .flat_map(|s| s.rows.iter().map(move |&(key, title)| (s.tab, key, title)))
        .filter(|(_, key, title)| {
            tr(title).to_lowercase().contains(&query) || key.to_lowercase().contains(&query)
        })
        .collect()
}

/// Words for where settings are saved: the project (`.cozzle/settings.json`) or all projects
/// (`~/.config/cozzle/settings.json`).
pub(super) mod scope_words {
    use crate::i18n::tr;

    pub fn reset() -> &'static str {
        tr("app.scope_words.reset")
    }
    pub fn revert() -> &'static str {
        tr("app.scope_words.revert")
    }
    pub fn created() -> &'static str {
        tr("app.scope_words.created")
    }
    pub fn show() -> &'static str {
        tr("app.scope_words.show")
    }
    pub fn saved_all() -> &'static str {
        tr("app.scope_words.saved_all")
    }
    pub fn project_wins() -> &'static str {
        tr("app.scope_words.project_wins")
    }
    pub fn save_all() -> &'static str {
        tr("app.scope_words.save_all")
    }
    pub fn save_project() -> &'static str {
        tr("app.scope_words.save_project")
    }
    pub fn all_only() -> &'static str {
        tr("app.scope_words.all_only")
    }
    pub fn save_failed() -> &'static str {
        tr("app.scope_words.save_failed")
    }
    pub fn read_failed() -> &'static str {
        tr("app.scope_words.read_failed")
    }
}

/// 설정 줄 아래 한 줄 설명(흐린 작은 글).
fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(theme::TEXT_CAPTION))
        .text_color(theme::text_muted())
        .child(text.into())
}

/// 키보드로 옮겨 다닐 수 있게 하고, 키보드 포커스일 때만 강조색 테두리를 보인다.
/// Enter·Space는 gpui가 누름(`on_click`)으로 바꿔 준다.
pub(super) fn focusable(element: Stateful<Div>, focus: &FocusHandle) -> Stateful<Div> {
    element
        .track_focus(focus)
        .tab_index(0)
        .border_1()
        .border_color(rgba(0x00000000))
        .focus_visible(|s| s.border_color(theme::accent()))
}

/// Narrowest a row label gets. Korean text breaks between any two letters, so this keeps a word or two per line.
const LABEL_MIN_W: f32 = 80.;
/// Narrowest a text field gets beside its label; with less room it moves below the label.
const INPUT_MIN_W: f32 = 120.;

/// One settings row: the label on the left (takes the free width, wraps when long), the control on the right.
/// With `focus` the whole row is one control: it can be pressed and fills on hover.
fn row_frame(
    id: impl Into<ElementId>,
    focus: Option<&FocusHandle>,
    label: Div,
    control: impl IntoElement,
) -> Stateful<Div> {
    row_shell(id, focus)
        .child(label.flex_1().min_w(px(LABEL_MIN_W)))
        .child(div().flex_shrink_0().child(control))
}

/// A row with a text field up to `width` wide. The label keeps its one-line width; when that and
/// `INPUT_MIN_W` do not fit side by side, the field moves below the label and takes the full row.
fn input_row(key: &'static str, label: Div, width: f32, input: Input) -> Stateful<Div> {
    // The field grows first and the auto margin keeps it at the right edge, also alone on its line.
    let field = div()
        .ml_auto()
        .flex_grow(1.)
        .flex_basis(px(INPUT_MIN_W))
        .max_w(px(width))
        .child(input)
        .drawn_as(|| format!("settings-field-{key}"));
    // The default (content) basis makes the row wrap before the label would break inside a word.
    let label = label.min_w(px(LABEL_MIN_W)).drawn_as(|| format!("settings-label-{key}"));
    row_shell(key, None).child(label).child(field).drawn_as(|| format!("settings-row-{key}"))
}

/// The row without its label and control. A control that does not fit beside the label wraps below it.
fn row_shell(id: impl Into<ElementId>, focus: Option<&FocusHandle>) -> Stateful<Div> {
    let row = div()
        .id(id)
        .min_h(px(theme::ROW_H))
        .px(px(10.))
        .py(px(5.))
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(12.))
        .gap_y(px(2.))
        .rounded(px(theme::RADIUS_CONTROL))
        .relative();
    match focus {
        Some(focus) => focusable(row, focus).child(crate::motion::hover_fill(
            theme::row_hover(),
            theme::RADIUS_CONTROL,
        )),
        None => row.border_1().border_color(rgba(0x00000000)),
    }
}

/// 설정 한 줄: 제목, 설명(비면 생략), 오른쪽 스위치. 다른 화면(언어 서버)도 쓰는 단순한 모양.
pub(crate) fn toggle_row(
    id: &'static str,
    title: &'static str,
    detail: &'static str,
    on: bool,
    toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(title)
        .when(!detail.is_empty(), |d| d.child(caption(detail)));
    row_frame(id, None, label, crate::motion::switch(on)).on_click(toggle)
}

/// 고르기 단추(위아래 화살표). 값이 길면 줄인다.
pub(super) fn popup_value(value: impl Into<SharedString>) -> Div {
    div()
        .h(px(theme::CONTROL_H))
        .pl(px(8.))
        .pr(px(4.))
        .flex()
        .items_center()
        .gap(px(4.))
        .rounded(px(theme::RADIUS_CONTROL))
        .bg(theme::control())
        .text_size(px(theme::TEXT_SMALL))
        .child(div().max_w(px(120.)).truncate().child(value.into()))
        .child(icon("chevrons-up-down", 12., theme::text_secondary()))
}

/// An entry of a choice menu. The current value is checked.
fn check_item(
    label: impl Into<SharedString>,
    on: bool,
    change: impl Fn(&mut Settings) + 'static,
) -> menu::Entry<CozzleApp> {
    let pick = move |this: &mut CozzleApp, _: &mut Window, cx: &mut Context<CozzleApp>| {
        this.change_settings(cx, &change)
    };
    menu::checked(item(label, pick), on)
}

impl CozzleApp {
    /// Focus handle of a keyboard control (settings, agent panel rows). Every frame must use the
    /// same handle for focus to stay.
    pub(super) fn settings_focus(&self, id: &str, cx: &App) -> FocusHandle {
        self.settings_focus
            .borrow_mut()
            .entry(id.to_owned())
            // 따로 만든 손잡이는 요소의 `tab_index`가 아니라 손잡이 자신의 표시로 Tab 순서에 든다.
            // 분류 막대가 내용보다 먼저 오게 순서 번호를 나눈다.
            .or_insert_with(|| {
                let order = if id.starts_with("settings-nav-") {
                    0
                } else {
                    1
                };
                cx.focus_handle().tab_stop(true).tab_index(order)
            })
            .clone()
    }

    /// 키보드 포커스가 있는 설정 컨트롤의 이름(화면 확인용).
    #[cfg(debug_assertions)]
    pub(super) fn settings_focused(&self, window: &Window) -> Option<String> {
        self.settings_focus
            .borrow()
            .iter()
            .find(|(_, h)| h.is_focused(window))
            .map(|(id, _)| id.clone())
    }

    pub(super) fn focus_settings_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_search
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    fn settings_query(&self, cx: &App) -> String {
        self.settings_search.read(cx).value().trim().to_owned()
    }

    fn clear_settings_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_search
            .update(cx, |s, cx| s.set_value("", window, cx));
    }

    /// A category button of a left rail (Settings, Agent): icon, plus the name when `wide`;
    /// narrow, the name shows as a tooltip.
    pub(super) fn rail_button(
        &self,
        id: &str,
        icon_name: &'static str,
        label: &'static str,
        on: bool,
        wide: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let color = if on {
            theme::text()
        } else {
            theme::text_secondary()
        };
        let button = div()
            .id(SharedString::from(id.to_owned()))
            .h(px(28.))
            .flex()
            .items_center()
            .gap(px(8.))
            .when(wide, |d| d.px(px(8.)))
            .when(!wide, |d| d.justify_center())
            .rounded(px(theme::RADIUS_CONTROL))
            .relative();
        focusable(button, &self.settings_focus(id, cx))
            .when(on, |d| d.bg(theme::selection()))
            .when(!on, |d| {
                d.child(crate::motion::hover_fill(
                    theme::row_hover(),
                    theme::RADIUS_CONTROL,
                ))
            })
            .when(!wide, |d| d.tooltip(tip(label)))
            .child(icon(icon_name, 15., color))
            .when(wide, |d| {
                d.child(
                    div()
                        .text_size(px(theme::TEXT_SMALL))
                        .text_color(color)
                        .truncate()
                        .child(label),
                )
            })
    }

    pub(super) fn render_settings(&self, cx: &Context<Self>) -> impl IntoElement {
        let query = self.settings_query(cx);
        let searching = !query.is_empty();
        let tab = self.settings_tab;
        // 패널이 넓으면 분류 이름까지, 좁으면 아이콘만(이름은 도움말 풍선과 페이지 제목에).
        let wide = self.inspector_width >= 440.;
        let rail = div()
            .flex_shrink_0()
            .w(px(if wide { 148. } else { 32. }))
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(SettingsTab::ALL.into_iter().enumerate().map(|(i, t)| {
                let on = t == tab && !searching;
                self.rail_button(&format!("settings-nav-{i}"), t.icon(), t.label(), on, wide, cx)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.settings_tab = t;
                        this.clear_settings_search(window, cx);
                        cx.notify();
                    }))
            }));

        let search = Input::new(&self.settings_search)
            .prefix(icon("search", 13., theme::text_muted()))
            .when(searching, |input| {
                input.suffix(
                    div()
                        .id("settings-search-clear")
                        .flex()
                        .items_center()
                        .tooltip(tip(tr("app.settings.clear_search")))
                        .child(icon("circle-x", 13., theme::text_muted()))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.clear_settings_search(window, cx);
                            cx.notify();
                        })),
                )
            });

        let body = if searching {
            self.render_settings_results(&query, cx)
        } else {
            self.render_settings_page(tab, cx)
        };
        let show_scope = searching || tab.has_scope();
        let problem = self.settings_problem();
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .gap(px(6.))
            .pt(px(4.))
            // 설정 안에서 Tab·⇧Tab은 다음·이전 컨트롤로. ⌘F는 찾기 칸으로.
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, window, cx| {
                let k = &event.keystroke;
                let m = k.modifiers;
                if k.key == "tab" && !m.platform && !m.control && !m.alt {
                    if m.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                    cx.stop_propagation();
                }
            }))
            .on_action(
                cx.listener(|this, _: &shortcuts::FindInTerminal, window, cx| {
                    this.focus_settings_search(window, cx)
                }),
            )
            .child(rail)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(div().pb(px(8.)).child(search))
                    .when(show_scope, |d| d.children(self.render_save_target(cx)))
                    .child(
                        div()
                            .id("settings-scroll")
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            // 확장 화면은 첫 묶음 제목이 분류 이름과 같아 페이지 제목을 두지 않는다.
                            .when(!searching && tab != SettingsTab::Extensions, |d| {
                                d.child(
                                    div()
                                        .px(px(13.))
                                        .pb(px(8.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(tab.label()),
                                )
                            })
                            .child(crate::motion::appear(
                                body,
                                SharedString::from(if searching {
                                    "settings-search".to_owned()
                                } else {
                                    format!("settings-{}", tab.label())
                                }),
                                crate::motion::FADE,
                            ))
                            .when(show_scope && problem.is_none(), |d| {
                                d.children(self.settings_error.clone().map(|e| {
                                    status_line(
                                        tr_args("common.settings_save_failed", &[("error", &e)]),
                                        true,
                                    )
                                    .px(px(10.))
                                }))
                            }),
                    ),
            )
    }

    /// 분류 한 쪽: 묶음 카드들, 그 뒤 접힌 "고급". 설정 파일이 없는 분류는 자기 화면을 그린다.
    fn render_settings_page(&self, tab: SettingsTab, cx: &Context<Self>) -> Div {
        let page = div().flex().flex_col();
        match tab {
            SettingsTab::Language => {
                let tabs: Vec<usize> = self
                    .workspaces
                    .iter()
                    .flat_map(|ws| ws.tabs.iter().map(|t| t.id))
                    .collect();
                let install = cx.listener(|this, id: &&'static str, window, cx| {
                    this.install_language_server(id, window, cx)
                });
                return page.child(crate::lsp::settings_panel(
                    &tabs,
                    std::rc::Rc::new(move |id, window, cx| install(&id, window, cx)),
                ));
            }
            SettingsTab::Extensions => return page.child(crate::extensions::settings_panel()),
            SettingsTab::Permissions => return page.child(crate::permissions::settings_panel()).child(self.render_computer_card(cx)),
            SettingsTab::Shortcuts => return page.child(shortcut_card(shortcut_rows(None))),
            _ => {}
        }
        let sections = SECTIONS.iter().filter(|s| s.tab == tab);
        let mut page = page.children(
            sections
                .clone()
                .filter(|s| !s.advanced)
                .map(|s| self.render_section(s, cx)),
        );
        let advanced: Vec<_> = sections.filter(|s| s.advanced).collect();
        if !advanced.is_empty() {
            let open = self.settings_advanced.contains(&tab);
            let id = format!("settings-advanced-{tab:?}");
            let toggle = div()
                .id(SharedString::from(id.clone()))
                .h(px(28.))
                .px(px(12.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(theme::RADIUS_CONTROL))
                .relative();
            page = page.child(
                focusable(toggle, &self.settings_focus(&id, cx))
                    .child(crate::motion::hover_fill(
                        theme::row_hover(),
                        theme::RADIUS_CONTROL,
                    ))
                    .text_size(px(theme::TEXT_CAPTION))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::text_muted())
                    .child(icon(
                        if open {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        },
                        10.,
                        theme::text_muted(),
                    ))
                    .child(tr("app.settings.advanced"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.settings_advanced.remove(&tab) {
                            this.settings_advanced.insert(tab);
                        }
                        cx.notify();
                    })),
            );
            if open {
                page = page.children(advanced.into_iter().map(|s| self.render_section(s, cx)));
            }
        }
        page
    }

    fn render_section(&self, section: &Section, cx: &Context<Self>) -> Div {
        let rows: Vec<_> = section
            .rows
            .iter()
            .filter_map(|&(key, title)| self.setting(key, title, cx))
            .collect();
        // Every row hidden on this system (or by another switch): no empty card.
        if rows.is_empty() {
            return div();
        }
        div()
            .flex()
            .flex_col()
            .children(section.title.map(|t| group_label(tr(t))))
            .child(group().children(rows))
    }

    /// 찾은 줄을 분류별 카드로. 설정 파일이 없는 분류는 이름이 맞으면 그 분류로 가는 줄을, 단축키는 맞는 키를 보인다.
    fn render_settings_results(&self, query: &str, cx: &Context<Self>) -> Div {
        let found = matching(query);
        let lower = query.to_lowercase();
        let shortcuts = shortcut_rows(Some(&lower));
        let mut list = div().flex().flex_col();
        let mut any = false;
        for tab in SettingsTab::ALL {
            let rows: Vec<AnyElement> = found
                .iter()
                .filter(|(t, ..)| *t == tab)
                .filter_map(|&(_, key, title)| self.setting(key, title, cx))
                .collect();
            let jump =
                (!tab.has_scope() && tab.label().to_lowercase().contains(&lower)).then(|| {
                    let id = format!("settings-jump-{tab:?}");
                    let label = div().child(tab.label());
                    row_frame(
                        SharedString::from(id.clone()),
                        Some(&self.settings_focus(&id, cx)),
                        label,
                        icon("chevron-right", 12., theme::text_muted()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.settings_tab = tab;
                        this.clear_settings_search(window, cx);
                        cx.notify();
                    }))
                });
            let keys = (tab == SettingsTab::Shortcuts && !shortcuts.is_empty())
                .then(|| shortcut_card(shortcuts.clone()));
            if rows.is_empty() && jump.is_none() && keys.is_none() {
                continue;
            }
            any = true;
            list = list.child(group_label(tab.label()));
            if !rows.is_empty() || jump.is_some() {
                list = list.child(group().children(rows).children(jump));
            }
            list = list.children(keys);
        }
        if !any {
            list = list.child(
                div()
                    .px(px(13.))
                    .py(px(12.))
                    .text_size(px(theme::TEXT_SMALL))
                    .text_color(theme::text_muted())
                    .child(tr("app.settings.no_results")),
            );
        }
        list
    }

    /// 이름 칸: 제목(긴 설명은 ⓘ 도움말 풍선, 이 프로젝트에 둘 수 없으면 자물쇠), 한 줄 설명, 범위 표시.
    fn row_label(
        &self,
        key: &'static str,
        title: &'static str,
        hint: Option<AnyElement>,
        info: Option<&'static str>,
        cx: &Context<Self>,
    ) -> Div {
        let head = div()
            .flex()
            .items_center()
            .gap(px(5.))
            .child(div().min_w(px(0.)).child(title))
            .children(info.map(|text| {
                div()
                    .id(SharedString::from(format!("settings-info-{key}")))
                    .flex_shrink_0()
                    .tooltip(tip(text))
                    .child(icon("info", 12., theme::text_muted()))
            }));
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(head)
            .children(hint)
            .children(self.scope_tag(key, cx))
    }

    fn toggle(
        &self,
        key: &'static str,
        title: &'static str,
        hint: Option<AnyElement>,
        info: Option<&'static str>,
        on: bool,
        click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        cx: &Context<Self>,
    ) -> AnyElement {
        // A policy-fixed row shows the enforced value and takes no clicks.
        if crate::policy::current().locks(key) {
            let hint = caption(tr("policy.managed")).into_any_element();
            return row_frame(
                key,
                None,
                self.row_label(key, title, Some(hint), info, cx),
                div().opacity(0.5).child(crate::motion::switch(on)),
            )
            .into_any_element();
        }
        row_frame(
            key,
            Some(&self.settings_focus(key, cx)),
            self.row_label(key, title, hint, info, cx),
            crate::motion::switch(on),
        )
        .on_click(click)
        .into_any_element()
    }

    fn flip(
        &self,
        key: &'static str,
        title: &'static str,
        info: Option<&'static str>,
        on: bool,
        flip: fn(&mut Settings),
        cx: &Context<Self>,
    ) -> AnyElement {
        let click = cx.listener(move |this, _, _, cx| this.change_settings(cx, flip));
        self.toggle(key, title, None, info, on, click, cx)
    }

    /// Title and value on one line. The lines below take the full width, or a narrow panel squeezes
    /// them beside the value.
    fn choice_row(
        &self,
        key: &'static str,
        focus: Option<&FocusHandle>,
        title: &'static str,
        hint: Option<AnyElement>,
        value: Div,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let below: Vec<AnyElement> = hint.into_iter().chain(self.scope_tag(key, cx)).collect();
        row_frame(key, focus, div().child(title), value).when(!below.is_empty(), |row| {
            let lines = div().w_full().flex().flex_col().gap(px(2.)).children(below);
            row.child(lines.drawn_as(|| format!("settings-below-{key}")))
        })
    }

    fn choice(
        &self,
        key: &'static str,
        title: &'static str,
        hint: Option<AnyElement>,
        value: impl Into<SharedString>,
        cx: &Context<Self>,
        entries: impl Fn(&mut CozzleApp, &mut Context<CozzleApp>) -> Vec<menu::Entry<CozzleApp>>
        + 'static,
    ) -> AnyElement {
        // Where the value is drawn, so a click anywhere on the row and the keyboard open the menu there.
        let (place, probe) = menu::place_probe();
        let value = popup_value(value)
            .drawn_as(|| format!("settings-value-{key}"))
            .relative()
            .child(probe);
        self.choice_row(key, Some(&self.settings_focus(key, cx)), title, hint, value, cx)
            .on_click(cx.listener(move |this, _, _, cx| {
                let list = entries(this, cx);
                this.open_control_menu(key, Menu::below(place.get(), list), cx);
            }))
        .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn choices(
        &self,
        key: &'static str,
        title: &'static str,
        hint: Option<AnyElement>,
        choices: settings::Choices,
        current: &'static str,
        cx: &Context<Self>,
        set: fn(&mut Settings, &'static str),
    ) -> AnyElement {
        let value = settings::label(choices, current);
        self.choice(key, title, hint, value, cx, move |_, _| {
            choices
                .iter()
                .map(|&(k, label)| check_item(tr(label), k == current, move |s| set(s, k)))
                .collect()
        })
    }

    /// 제목과 −·+ 단추 사이의 값. 단추마다 키보드로 누를 수 있다.
    fn stepper(
        &self,
        key: &'static str,
        title: &'static str,
        value: String,
        cx: &Context<Self>,
        step: fn(&mut CozzleApp, f32, &mut Context<CozzleApp>),
    ) -> AnyElement {
        let button = |part: &str, label: &'static str, delta: f32| {
            let id = format!("{key}-{part}");
            let b = div()
                .id(SharedString::from(id.clone()))
                .size(px(theme::CONTROL_H))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(theme::RADIUS_CONTROL))
                .bg(theme::control())
                .font_weight(FontWeight::MEDIUM)
                .hover(|s| s.bg(theme::control_hover()));
            focusable(b, &self.settings_focus(&id, cx))
                .on_click(cx.listener(move |this, _, _, cx| step(this, delta, cx)))
                .child(label)
        };
        let control = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(button("down", "−", -1.))
            .child(
                div()
                    .w(px(32.))
                    .flex()
                    .justify_center()
                    .font_family(theme::mono_font())
                    .child(value),
            )
            .child(button("up", "+", 1.));
        row_frame(
            key,
            None,
            self.row_label(key, title, None, None, cx),
            control,
        )
        .into_any_element()
    }

    /// 보조 단추. 키보드로 누를 수 있다.
    fn settings_button(&self, id: &str, label: &'static str, cx: &Context<Self>) -> Stateful<Div> {
        let b = div()
            .id(SharedString::from(id.to_owned()))
            .h(px(theme::CONTROL_H))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(px(theme::RADIUS_CONTROL))
            .text_size(px(theme::TEXT_SMALL))
            .bg(theme::control())
            .hover(|s| s.bg(theme::control_hover()));
        focusable(b, &self.settings_focus(id, cx)).child(label)
    }

    /// 설정 줄 하나. 지금 보이지 않는 줄(셸을 고르지 않았을 때의 셸 인자)은 `None`.
    fn setting(
        &self,
        key: &'static str,
        title: &'static str,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let s = self.shown();
        // Which notifications, their sound and their groups only matter while system notifications are on.
        if !s.system_notifications
            && matches!(
                key,
                "notifyNeedsInput" | "notifyTurnDone" | "notifyFailed" | "notificationSound" | "notificationGrouping"
            )
        {
            return None;
        }
        // Both drive macOS's own notifications; elsewhere the system decides.
        if matches!(key, "notificationSound" | "notificationGrouping") && !cfg!(target_os = "macos") {
            return None;
        }
        // A WebKitGTK workaround; the other systems' web views do not read it.
        if key == "browserSafeRendering" && !cfg!(target_os = "linux") {
            return None;
        }
        let title = tr(title);
        let new_tabs =
            || Some(caption(tr("app.terminal_settings.new_tabs_only")).into_any_element());
        Some(match key {
            "language" => self.language_choice(title, s.language, cx),
            "browserSafeRendering" => self.choices(
                key,
                title,
                Some(caption(tr("app.browser_settings.safe_rendering_hint")).into_any_element()),
                settings::SAFE_RENDERINGS,
                s.browser_safe_rendering,
                cx,
                |s, v| s.browser_safe_rendering = v,
            ),
            "usageDisplay" => self.choices(
                key,
                title,
                None,
                settings::USAGE_DISPLAYS,
                s.usage_display,
                cx,
                |s, v| s.usage_display = v,
            ),
            "editorAgent" => self.choices(
                key,
                title,
                None,
                settings::EDITOR_AGENTS,
                s.editor_agent,
                cx,
                |s, v| s.editor_agent = v,
            ),
            "editorInlineProblems" => self.flip(
                key,
                title,
                None,
                s.editor_inline_problems,
                |s| s.editor_inline_problems = !s.editor_inline_problems,
                cx,
            ),
            "editorVimMode" => self.flip(
                key,
                title,
                None,
                s.editor_vim_mode,
                |s| s.editor_vim_mode = !s.editor_vim_mode,
                cx,
            ),
            "editorFormatOnSave" => self.flip(
                key,
                title,
                None,
                s.editor_format_on_save,
                |s| s.editor_format_on_save = !s.editor_format_on_save,
                cx,
            ),
            "editorInlineBlame" => self.flip(
                key,
                title,
                None,
                s.editor_inline_blame,
                |s| s.editor_inline_blame = !s.editor_inline_blame,
                cx,
            ),
            "updateCheck" => self.flip(
                key,
                title,
                Some(tr("app.settings.update_check_detail")),
                s.update_check,
                |s| s.update_check = !s.update_check,
                cx,
            ),
            "updateHour" => self.update_hour_choice(title, s.update_hour, cx),
            "systemNotifications" => {
                let click = cx.listener(|this, _, _, cx| {
                    this.change_settings(cx, |s| s.system_notifications = !s.system_notifications)
                });
                self.toggle(
                    key,
                    title,
                    Some(
                        caption(tr("app.settings.system_notifications_detail")).into_any_element(),
                    ),
                    None,
                    s.system_notifications,
                    click,
                    cx,
                )
            }
            "notifyNeedsInput" => self.flip(
                key,
                title,
                None,
                s.notify_needs_input,
                |s| s.notify_needs_input = !s.notify_needs_input,
                cx,
            ),
            "notifyTurnDone" => self.flip(
                key,
                title,
                None,
                s.notify_turn_done,
                |s| s.notify_turn_done = !s.notify_turn_done,
                cx,
            ),
            "notifyFailed" => self.flip(
                key,
                title,
                None,
                s.notify_failed,
                |s| s.notify_failed = !s.notify_failed,
                cx,
            ),
            "notificationSound" => self.flip(
                key,
                title,
                None,
                s.notification_sound,
                |s| s.notification_sound = !s.notification_sound,
                cx,
            ),
            "notificationGrouping" => self.choices(
                key,
                title,
                None,
                settings::NOTIFICATION_GROUPINGS,
                s.notification_grouping,
                cx,
                |s, v| s.notification_grouping = v,
            ),
            NOTIFY_TEST => row_frame(
                key,
                None,
                self.row_label(key, title, None, None, cx),
                self.settings_button("notify-test", tr("app.settings.notify_send"), cx)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.alert(
                            tr("app.settings.notify_test_title"),
                            tr("app.settings.notify_test_body"),
                            false,
                        );
                        cx.notify();
                    })),
            )
            .into_any_element(),
            CODEX_SKILL => self.codex_skill_row(key, title, cx),
            GEMINI_EXTENSION => self.gemini_extension_row(key, title, cx),
            AGENTS => agents_rows().into_any_element(),
            "bypassPermissions" => self.flip(
                key,
                title,
                Some(tr("app.settings.bypass_detail")),
                s.bypass_permissions,
                |s| s.bypass_permissions = !s.bypass_permissions,
                cx,
            ),
            "bypassAutoAllow" => self.flip(
                key,
                title,
                Some(tr("app.settings.bypass_auto_allow_detail")),
                s.bypass_auto_allow,
                |s| s.bypass_auto_allow = !s.bypass_auto_allow,
                cx,
            ),
            "bypassRemovals" => self.removals_choice(title, s.removals_in_use(), cx),
            "auditLog" => self.flip(
                key,
                title,
                Some(tr("app.settings.audit_log_detail")),
                s.audit_log,
                |s| s.audit_log = !s.audit_log,
                cx,
            ),
            "keepAwake" => self.flip(
                key,
                title,
                None,
                s.keep_awake,
                |s| s.keep_awake = !s.keep_awake,
                cx,
            ),
            "terminalFollowGhostty" => self.ghostty_row(key, title, cx),
            "terminalFont" => {
                let font = s
                    .font_family
                    .clone()
                    .unwrap_or_else(|| tr("app.terminal_settings.default_font").into());
                self.choice(key, title, None, font, cx, |this, cx| {
                    let current = this.shown().font_family.clone();
                    let mut entries = vec![check_item(
                        tr("app.terminal_settings.default_font"),
                        current.is_none(),
                        |s| s.font_family = None,
                    )];
                    entries.extend(mono_fonts(cx).iter().map(|name| {
                        let family = name.clone();
                        check_item(name.clone(), current.as_ref() == Some(name), move |s| {
                            s.font_family = Some(family.clone())
                        })
                    }));
                    entries
                })
            }
            "terminalFontSize" => self.stepper(
                key,
                title,
                format!("{:.0}", s.terminal_font_size),
                cx,
                |this, delta, cx| this.set_font_size(this.shown().terminal_font_size + delta, cx),
            ),
            "terminalFontWeight" => self.choices(
                key,
                title,
                None,
                settings::WEIGHTS,
                s.font_weight,
                cx,
                |s, v| s.font_weight = v,
            ),
            "terminalLineHeight" => self.stepper(
                key,
                title,
                format!("{:.1}", s.line_height),
                cx,
                |this, delta, cx| {
                    this.change_settings(cx, |s| {
                        // 0.1씩 움직인다. 부동소수 오차가 쌓이지 않게 반올림한다.
                        let next = ((s.line_height + delta * 0.1) * 10.).round() / 10.;
                        s.line_height =
                            next.clamp(settings::MIN_LINE_HEIGHT, settings::MAX_LINE_HEIGHT);
                    })
                },
            ),
            "terminalTheme" => match s.ghostty_colors() {
                // Ghostty 색을 따르면 Ghostty 테마 이름을 보인다. 고르면 cozzle 테마가 앞선다.
                Some(_) => {
                    let name = s
                        .ghostty
                        .as_ref()
                        .and_then(|g| g.theme.clone())
                        .unwrap_or_else(|| "Ghostty".into());
                    self.choice(key, title, None, name, cx, |_, _| {
                        settings::THEMES
                            .iter()
                            .map(|&(k, label)| {
                                check_item(tr(label), false, move |s| {
                                    s.theme = k;
                                    s.explicit.insert("terminalTheme");
                                })
                            })
                            .collect()
                    })
                }
                None => self.choices(key, title, None, settings::THEMES, s.theme, cx, |s, v| {
                    s.theme = v
                }),
            },
            "terminalCursor" => {
                self.choices(key, title, None, settings::CURSORS, s.cursor, cx, |s, v| {
                    s.cursor = v
                })
            }
            "terminalCursorBlink" => self.flip(
                key,
                title,
                None,
                s.cursor_blink,
                |s| s.cursor_blink = !s.cursor_blink,
                cx,
            ),
            "terminalCopyOnSelect" => self.flip(
                key,
                title,
                None,
                s.copy_on_select,
                |s| s.copy_on_select = !s.copy_on_select,
                cx,
            ),
            "terminalPasteWarning" => self.flip(
                key,
                title,
                None,
                s.paste_warning,
                |s| s.paste_warning = !s.paste_warning,
                cx,
            ),
            "terminalConfirmClose" => self.flip(
                key,
                title,
                None,
                s.confirm_close,
                |s| s.confirm_close = !s.confirm_close,
                cx,
            ),
            "terminalStartDir" => self.choices(
                key,
                title,
                None,
                settings::START_DIRS,
                s.start_dir,
                cx,
                |s, v| s.start_dir = v,
            ),
            "terminalBell" => {
                self.choices(key, title, None, settings::BELLS, s.bell, cx, |s, v| {
                    s.bell = v
                })
            }
            "terminalScrollMultiplier" => {
                let current = s.scroll_multiplier;
                let times = |m: f32| format!("{}×", (f64::from(m) * 100.).round() / 100.);
                self.choice(key, title, None, times(current), cx, move |_, _| {
                    settings::SCROLL_STEPS
                        .into_iter()
                        .map(|step| {
                            check_item(times(step), (step - current).abs() < 0.001, move |s| {
                                s.scroll_multiplier = step
                            })
                        })
                        .collect()
                })
            }
            "terminalShell" => {
                let shell = s
                    .shell
                    .clone()
                    .unwrap_or_else(|| tr("app.terminal_settings.login_shell").into());
                self.choice(key, title, new_tabs(), shell, cx, |this, _| {
                    let current = this.shown().shell.clone();
                    let mut entries = vec![check_item(
                        tr("app.terminal_settings.login_shell"),
                        current.is_none(),
                        |s| s.shell = None,
                    )];
                    entries.extend(system_shells().into_iter().map(|path| {
                        let on = current.as_ref() == Some(&path);
                        let chosen = path.clone();
                        check_item(path, on, move |s| s.shell = Some(chosen.clone()))
                    }));
                    entries
                })
            }
            "terminalShellArgs" => {
                s.shell.as_ref()?;
                input_row(
                    key,
                    self.row_label(key, title, None, None, cx),
                    120.,
                    Input::new(&self.shell_args_input),
                )
                .into_any_element()
            }
            "agentRules" | "workspaceAgentRules" => {
                let root = self.workspaces.get(self.active_workspace).map(|ws| ws.root.clone());
                let scope = if key == "agentRules" { None } else { Some(root?) };
                let input = self.rules_inputs.get(&scope)?;
                let hint = caption(tr("app.settings.agent_rules_hint")).into_any_element();
                div()
                    .id(key)
                    .px(px(10.))
                    .py(px(5.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(self.row_label(key, title, Some(hint), None, cx))
                    .child(gpui_kit::component::input::Textarea::new(input))
                    .into_any_element()
            }
            "containerImage" => input_row(
                key,
                self.row_label(key, title, None, None, cx),
                220.,
                Input::new(&self.container_image_input),
            )
            .into_any_element(),
            "containerNetwork" => self.choices(
                key,
                title,
                None,
                settings::CONTAINER_NETWORKS,
                s.container_network,
                cx,
                |s, v| s.container_network = v,
            ),
            "terminalScrollback" => self.choices(
                key,
                title,
                new_tabs(),
                settings::SCROLLBACK,
                s.scrollback,
                cx,
                |s, v| s.scrollback = v,
            ),
            "browser.searchEngine" => {
                use crate::settings::SearchEngine;
                let current = s.browser.search;
                self.choice(key, title, None, current.label(), cx, move |_, _| {
                    SearchEngine::ALL
                        .into_iter()
                        .map(|engine| {
                            check_item(engine.label(), engine == current, move |s| {
                                s.browser.search = engine
                            })
                        })
                        .collect()
                })
            }
            "browser.startPage" => {
                let value = s
                    .browser
                    .start_page
                    .clone()
                    .unwrap_or_else(|| tr("app.browser_settings.blank_page").into());
                self.choice(key, title, None, value, cx, |this, cx| {
                    let start = this.shown().browser.start_page.clone();
                    let current = this
                        .active_browser()
                        .map(|b| b.read(cx).url(cx))
                        .filter(|url| url.starts_with("http://") || url.starts_with("https://"));
                    let mut entries = vec![check_item(
                        tr("app.browser_settings.blank_page"),
                        start.is_none(),
                        |s| s.browser.start_page = None,
                    )];
                    entries.extend(start.clone().map(|url| check_item(url, true, |_| {})));
                    entries.extend(
                        current
                            .filter(|url| start.as_ref() != Some(url))
                            .map(|url| {
                                check_item(
                                    tr("app.browser_settings.use_current"),
                                    false,
                                    move |s| s.browser.start_page = Some(url.clone()),
                                )
                            }),
                    );
                    entries
                })
            }
            "browser.device" => {
                use crate::browser::Device;
                let current = s.browser.device.clone();
                let value = Device::ALL
                    .into_iter()
                    .find(|d| d.name() == current)
                    .map_or(current.clone(), |d| d.label().to_string());
                self.choice(key, title, None, value, cx, move |_, _| {
                    Device::ALL
                        .into_iter()
                        .map(|device| {
                            check_item(device.label(), device.name() == current, move |s| {
                                s.browser.device = device.name().into()
                            })
                        })
                        .collect()
                })
            }
            "browser.zoom" => {
                let current = s.browser.zoom;
                let percent = |step: f64| format!("{:.0}%", step * 100.);
                self.choice(key, title, None, percent(current), cx, move |_, _| {
                    settings::ZOOM_STEPS
                        .into_iter()
                        .map(|step| {
                            check_item(percent(step), (step - current).abs() < 0.001, move |s| {
                                s.browser.zoom = step
                            })
                        })
                        .collect()
                })
            }
            "browser.externalLinks" => self.flip(
                key,
                title,
                None,
                s.browser.external_links,
                |s| s.browser.external_links = !s.browser.external_links,
                cx,
            ),
            "browser.agentLoginConfirm" => self.flip(
                key,
                title,
                Some(tr("app.browser_settings.agent_login_confirm_detail")),
                s.browser.agent_login_confirm,
                |s| s.browser.agent_login_confirm = !s.browser.agent_login_confirm,
                cx,
            ),
            // macOS keeps saved logins in the Keychain and has no vault.
            "browser.loginVaultLock" if cfg!(all(target_os = "macos", not(test))) => return None,
            "browser.loginVaultLock" => self.vault_lock_choice(title, s.vault_lock_in_use(), cx),
            // Systems without the engine show neither row.
            "browser.engine" if crate::chromium_engine::IS_AVAILABLE => self.choices(
                key,
                title,
                Some(caption(tr("app.browser_settings.engine_detail")).into_any_element()),
                settings::ENGINES,
                s.browser.engine,
                cx,
                |s, v| s.browser.engine = v,
            ),
            #[cfg(chromium)]
            CHROMIUM => self.chromium_row(key, title, cx)?,
            LOGINS => self.logins_panel.clone().into_any_element(),
            SSH_LOGINS => self.ssh_panel.clone().into_any_element(),
            SITE_DATA => self.site_data_row(key, title, cx),
            _ => return None,
        })
    }

    /// Codex 스킬 줄. 사용자가 누를 때만 `~/.codex/skills/cozzle`에 깔거나 새 판으로 바꾼다.
    /// cozzle이 깔지 않은 같은 이름 폴더가 있으면 단추 없이 알리기만 한다.
    fn codex_skill_row(
        &self,
        key: &'static str,
        title: &'static str,
        cx: &Context<Self>,
    ) -> AnyElement {
        use crate::agent_skill::CodexSkill;
        let home = crate::sessions::home_dir().map(|h| crate::sessions::codex_dir(&h));
        let state = home.as_deref().map(crate::agent_skill::codex_skill_state);
        let label = self.row_label(
            key,
            title,
            Some(caption(tr("app.settings.codex_skill_detail")).into_any_element()),
            None,
            cx,
        );
        let control = match (home, state) {
            (Some(home), Some(state @ (CodexSkill::Missing | CodexSkill::Old))) => {
                let text = if state == CodexSkill::Missing {
                    tr("app.settings.codex_skill_install")
                } else {
                    tr("app.settings.codex_skill_update")
                };
                self.settings_button("codex-skill", text, cx)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        match crate::agent_skill::install_codex_skill(&home) {
                            Ok(()) => this.alert(tr("app.settings.codex_skill_done"), "", false),
                            Err(path) => this.alert(tr("app.settings.codex_skill_failed"), path, true),
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            }
            (_, Some(CodexSkill::Current)) => caption(tr("app.settings.codex_skill_current"))
                .into_any_element(),
            _ => caption(tr("app.settings.codex_skill_foreign")).into_any_element(),
        };
        row_frame(key, None, label, control).into_any_element()
    }

    /// Gemini CLI extension row: install, update or remove `~/.gemini/extensions/cozzle` on request.
    fn gemini_extension_row(
        &self,
        key: &'static str,
        title: &'static str,
        cx: &Context<Self>,
    ) -> AnyElement {
        use crate::agent_skill::CodexSkill;
        let home = crate::sessions::home_dir();
        let state = home.as_deref().map(crate::agent_skill::gemini_extension_state);
        let label = self.row_label(
            key,
            title,
            Some(caption(tr("app.settings.gemini_extension_detail")).into_any_element()),
            None,
            cx,
        );
        let button = |id: &str, text: &'static str, remove: bool, home: PathBuf| {
            self.settings_button(id, text, cx)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let done = if remove {
                        crate::agent_skill::remove_gemini_extension(&home)
                            .map(|()| tr("app.settings.gemini_extension_removed"))
                    } else {
                        crate::agent_skill::install_gemini_extension(&home)
                            .map(|()| tr("app.settings.gemini_extension_done"))
                    };
                    match done {
                        Ok(title) => this.alert(title, "", false),
                        Err(path) => {
                            this.alert(tr("app.settings.gemini_extension_failed"), path, true)
                        }
                    }
                    cx.notify();
                }))
                .into_any_element()
        };
        let control = match (home, state) {
            (Some(home), Some(CodexSkill::Missing)) => button(
                "gemini-install",
                tr("app.settings.codex_skill_install"),
                false,
                home,
            ),
            (Some(home), Some(state @ (CodexSkill::Old | CodexSkill::Current))) => div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(if state == CodexSkill::Old {
                    button(
                        "gemini-update",
                        tr("app.settings.codex_skill_update"),
                        false,
                        home.clone(),
                    )
                } else {
                    caption(tr("app.settings.codex_skill_current")).into_any_element()
                })
                .child(button(
                    "gemini-remove",
                    tr("app.settings.gemini_extension_remove"),
                    true,
                    home,
                ))
                .into_any_element(),
            _ => caption(tr("app.settings.gemini_extension_foreign")).into_any_element(),
        };
        row_frame(key, None, label, control).into_any_element()
    }

    /// 화면 언어 줄. 언어 이름은 그 언어로 쓴 그대로 보인다("시스템 설정 따르기"만 번역).
    /// 제목에 늘 "Language"를 붙여, 모르는 언어로 바꿔도 다시 찾을 수 있게 한다.
    fn language_choice(
        &self,
        title: &'static str,
        current: &'static str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let name = |key: &'static str, label: &'static str| {
            if key == "system" { tr(label) } else { label }
        };
        let value = settings::LANGUAGES
            .iter()
            .find(|(key, _)| *key == current)
            .map_or(tr("settings.language.system"), |&(key, label)| {
                name(key, label)
            });
        self.choice("language", title, None, value, cx, move |_, _| {
            settings::LANGUAGES
                .iter()
                .map(|&(key, label)| {
                    check_item(name(key, label), key == current, move |s| s.language = key)
                })
                .collect()
        })
    }

    /// Auto-lock of the saved-login vault. Only an unlocked vault can take the choice, since the vault
    /// keeps it; a longer time that someone wrote into the settings file is not shown as in use.
    fn vault_lock_choice(&self, title: &'static str, current: VaultLock, cx: &Context<Self>) -> AnyElement {
        let key = "browser.loginVaultLock";
        let name = |lock: VaultLock| match lock {
            VaultLock::Min15 => tr("logins.vault.auto_lock_15m"),
            VaultLock::Hour1 => tr("logins.vault.auto_lock_1h"),
            VaultLock::Hour4 => tr("logins.vault.auto_lock_4h"),
            VaultLock::Quit => tr("logins.vault.auto_lock_quit"),
        };
        let policy = crate::policy::current();
        let fixed = if policy.locks(key) {
            Some(tr("policy.managed"))
        } else if !crate::login_vault::shared().is_unlocked() {
            Some(tr("logins.vault.auto_lock_unlock"))
        } else {
            None
        };
        if let Some(why) = fixed {
            let hint = caption(why).into_any_element();
            let value = popup_value(name(current)).opacity(0.5).drawn_as(|| format!("settings-value-{key}"));
            return self.choice_row(key, None, title, Some(hint), value, cx).into_any_element();
        }
        let hint = caption(tr("logins.vault.auto_lock_detail")).into_any_element();
        let cap = policy.vault_lock_cap().unwrap_or(VaultLock::Quit);
        self.choice(key, title, Some(hint), name(current), cx, move |_, _| {
            let choices = VaultLock::ALL.into_iter().filter(|lock| *lock <= cap);
            choices
                .map(|lock| {
                    let pick = move |this: &mut CozzleApp, _: &mut Window, cx: &mut Context<CozzleApp>| {
                        this.set_vault_lock(lock, cx)
                    };
                    menu::checked(item(name(lock), pick), lock == current)
                })
                .collect()
        })
    }

    /// The user chose how long the saved-login vault stays open. A command must ask the user first
    /// when `lock` is longer than `Vault::approved`.
    pub(super) fn set_vault_lock(&mut self, lock: VaultLock, cx: &mut Context<Self>) {
        let approved = crate::logins::in_store(false, move || crate::login_vault::shared().approve(lock));
        cx.spawn(async move |this, cx| {
            let result = approved.await;
            this.update(cx, |this, cx| match result {
                Ok(()) => this.change_settings(cx, |s| s.browser.login_vault_lock = lock),
                Err(error) => {
                    this.settings_error = Some(error);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Which removals pass without a card. A policy that forbids a step leaves it out and says so.
    fn removals_choice(&self, title: &'static str, current: Removals, cx: &Context<Self>) -> AnyElement {
        let key = "bypassRemovals";
        let name = |step: Removals| match step {
            Removals::Ask => tr("app.settings.removals_ask"),
            Removals::Basic => tr("app.settings.removals_basic"),
            Removals::Wider => tr("app.settings.removals_wider"),
        };
        let policy = crate::policy::current();
        let cap = policy.removals_cap().unwrap_or_default();
        let is_managed = cap < Removals::Wider;
        let hint = caption(tr(if is_managed { "policy.managed" } else { "app.settings.bypass_removals_detail" }));
        let hint = Some(hint.into_any_element());
        if policy.locks(key) {
            let value = popup_value(name(current)).opacity(0.5).drawn_as(|| format!("settings-value-{key}"));
            return self.choice_row(key, None, title, hint, value, cx).into_any_element();
        }
        self.choice(key, title, hint, name(current), cx, move |_, _| {
            let steps = Removals::ALL.into_iter().filter(|step| *step <= cap);
            steps
                .map(|step| {
                    let pick = move |this: &mut CozzleApp, _: &mut Window, cx: &mut Context<CozzleApp>| {
                        this.set_removals(step, cx)
                    };
                    menu::checked(item(name(step), pick), step == current)
                })
                .collect()
        })
    }

    /// The user chose which removals pass without a card.
    pub(super) fn set_removals(&mut self, step: Removals, cx: &mut Context<Self>) {
        match settings::approve_removals(step) {
            Ok(()) => self.change_settings(cx, |s| s.bypass_removals = step),
            Err(error) => {
                self.settings_error = Some(error);
                cx.notify();
            }
        }
    }

    /// Hour of the day for the automatic update check, or any time. A policy hour shows dimmed.
    fn update_hour_choice(
        &self,
        title: &'static str,
        current: Option<u8>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let key = "updateHour";
        let name = |hour: Option<u8>| match hour {
            Some(h) => SharedString::from(format!("{h:02}:00")),
            None => tr("app.settings.update_hour_any").into(),
        };
        if crate::policy::current().locks(key) {
            let hint = caption(tr("policy.managed")).into_any_element();
            let value = popup_value(name(current)).opacity(0.5).drawn_as(|| format!("settings-value-{key}"));
            return self.choice_row(key, None, title, Some(hint), value, cx).into_any_element();
        }
        let hint = caption(tr("app.settings.update_hour_detail")).into_any_element();
        self.choice(key, title, Some(hint), name(current), cx, move |_, _| {
            std::iter::once(None)
                .chain((0..24).map(Some))
                .map(|hour| check_item(name(hour), hour == current, move |s| s.update_hour = hour))
                .collect()
        })
    }

    /// Ghostty 설정 따르기: 읽은 파일(또는 없음)과 다시 읽기, 없는 글꼴이 있으면 그 이름.
    fn ghostty_row(
        &self,
        key: &'static str,
        title: &'static str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let following = self.shown().follows_ghostty(self.ghostty.is_some());
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let file = self
            .ghostty
            .as_ref()
            .and_then(|g| g.files.first())
            .map(
                |p| match home.as_ref().and_then(|h| p.strip_prefix(h).ok()) {
                    Some(rest) => format!("~/{}", rest.display()),
                    None => p.display().to_string(),
                },
            )
            .unwrap_or_else(|| tr("app.terminal_settings.ghostty_none").into());
        let missing = self
            .ghostty
            .as_ref()
            .and_then(|g| g.missing_font.clone())
            .filter(|_| following);
        let hint = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                caption(file).flex().items_center().gap(px(6.)).child(
                    div()
                        .id("ghostty-reload")
                        .flex_shrink_0()
                        .text_color(theme::accent())
                        .hover(|d| d.underline())
                        // 줄 전체가 스위치라, 다시 읽기를 누를 때 스위치가 바뀌지 않게 한다.
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.reload_ghostty(cx)
                        }))
                        .child(tr("app.terminal_settings.ghostty_reload")),
                ),
            )
            .children(missing.map(|font| {
                caption(tr_args(
                    "app.terminal_settings.ghostty_missing_font",
                    &[("font", &font)],
                ))
            }));
        let click = cx.listener(|this, _, _, cx| this.toggle_follow_ghostty(cx));
        self.toggle(
            key,
            title,
            Some(hint.into_any_element()),
            None,
            following,
            click,
            cx,
        )
    }

    /// 사이트 데이터 지우기. 한 번 더 눌러야 지운다.
    /// The optional engine: its size before the download, the progress, and how to remove it. Shown
    /// while Chromium is chosen or still on the disk.
    #[cfg(chromium)]
    fn chromium_row(&self, key: &'static str, title: &'static str, cx: &Context<Self>) -> Option<AnyElement> {
        use crate::chromium_engine::{State, describe, state};
        let is_on = self.user_settings.browser.engine == "chromium";
        let state = state(is_on);
        if state == State::Missing && !is_on {
            return None;
        }
        let report = |this: &mut Self, result: Result<(), String>, cx: &mut Context<Self>| {
            if let Err(error) = result {
                this.alert(tr("chromium.title"), error, true);
            }
            cx.notify();
        };
        let has_engine = crate::cef_store::is_installed();
        let is_busy = crate::cef_store::is_busy();
        let licenses = crate::cef_store::credits().map(|file| {
            self.settings_button("chromium-licenses", tr("chromium.licenses"), cx)
                .on_click(cx.listener(move |_, _, _, cx| cx.open_with_system(&file)))
        });
        let remove = (has_engine && !is_busy).then(|| {
            self.settings_button("chromium-remove", tr("chromium.remove"), cx)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let result = this.remove_chromium(cx);
                    report(this, result, cx);
                }))
        });
        let download = (!has_engine && !is_busy && state != State::Refused).then(|| {
            self.settings_button("chromium-download", tr("chromium.download"), cx)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let result = this.install_chromium(cx);
                    report(this, result, cx);
                }))
        });
        let hint = caption(describe(&state)).into_any_element();
        let buttons = div().flex().gap(px(4.)).children(licenses).children(remove).children(download);
        Some(row_frame(key, None, self.row_label(key, title, Some(hint), None, cx), buttons).into_any_element())
    }

    fn site_data_row(
        &self,
        key: &'static str,
        title: &'static str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let confirm = self.confirm_clear_site_data;
        let hint = match crate::browser_data::not_kept().filter(|_| !confirm) {
            Some(reason) => div()
                .child(caption(tr("app.site_data.detail").to_owned()))
                .child(caption(reason.text().to_owned())),
            None if confirm => caption(Self::site_data_question()),
            None => caption(tr("app.site_data.detail").to_owned()),
        };
        let control = if confirm {
            div()
                .flex()
                .gap(px(4.))
                .child(
                    self.settings_button("clear-site-data-confirm", tr("app.clear_all"), cx)
                        .bg(theme::deleted())
                        .on_click(cx.listener(|this, _, _, cx| {
                            // It also tells the result.
                            this.clear_site_data(None, cx).ok();
                        })),
                )
                .child(
                    self.settings_button("clear-site-data-cancel", tr("common.cancel"), cx)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.confirm_clear_site_data = false;
                            cx.notify();
                        })),
                )
        } else {
            div().child(
                self.settings_button("clear-site-data", tr("app.site_data.clear"), cx)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.confirm_clear_site_data = true;
                        cx.notify();
                    })),
            )
        };
        row_frame(
            key,
            None,
            self.row_label(key, title, Some(hint.into_any_element()), None, cx),
            control,
        )
        .into_any_element()
    }

    /// 프로젝트 파일을 읽거나 쓰지 못한 까닭. 있으면 범위 컨트롤 밑에 보이고 저장을 막는다.
    fn settings_problem(&self) -> Option<String> {
        let ws = self.workspaces.get(self.active_workspace)?;
        ws.settings
            .error
            .clone()
            .map(|e| format!("{}: {e}", scope_words::read_failed()))
            .or_else(|| self.settings_error.clone())
    }

    /// Where edits are saved, once at the top of the panel: "Save for all | Save to project". Only
    /// with an open project. Segments share the width and their labels wrap, so a narrow panel never
    /// overlaps them. Below it: the project file just created (with Show) or why it cannot be used.
    fn render_save_target(&self, cx: &Context<Self>) -> Option<Div> {
        use scope_words as w;
        let ws = self.workspaces.get(self.active_workspace)?;
        let segment = |to: settings::SaveTarget, label: &'static str| {
            let on = ws.save_target == to;
            let id = format!("settings-save-{to:?}");
            let seg = div()
                .id(SharedString::from(id.clone()))
                .flex_1()
                .min_w(px(0.))
                .min_h(px(22.))
                .px(px(6.))
                .py(px(2.))
                .flex()
                .items_center()
                .justify_center()
                .text_center()
                .rounded(px(4.))
                .text_size(px(theme::TEXT_CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if on {
                    rgb(0xFFFFFF)
                } else {
                    theme::text_secondary()
                })
                .when(on, |s| s.bg(theme::segment_on()))
                .when(!on, |s| s.hover(|s| s.text_color(theme::text())))
                // Text wraps only in a box of a set width.
                .child(div().w_full().min_w(px(0.)).child(label));
            focusable(seg, &self.settings_focus(&id, cx))
                .on_click(cx.listener(move |this, _, _, cx| this.set_save_target(to, cx)))
        };
        let tip_text = tr_args("app.scope_words.project_tip", &[("name", &ws.name)]);
        let track = div()
            .flex()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(theme::RADIUS_CONTROL))
            .bg(theme::segment_track())
            .child(segment(settings::SaveTarget::All, w::save_all()))
            .child(
                segment(settings::SaveTarget::Project, w::save_project())
                    .tooltip(move |_, cx| cx.new(|_| Tip(tip_text.clone().into())).into()),
            );
        // Creating the project file shows here for a few seconds, with Show.
        let created = self
            .settings_notice
            .as_ref()
            .filter(|n| n.key.is_none())
            .map(|n| {
                let root = ws.root.clone();
                crate::motion::appear(
                    div()
                        .px(px(2.))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(8.))
                        .text_size(px(theme::TEXT_CAPTION))
                        .text_color(theme::text_secondary())
                        .child(n.text)
                        .child(
                            div()
                                .id("settings-file-show")
                                .text_color(theme::accent())
                                .hover(|d| d.underline())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let file = settings::workspace_file(&root);
                                    if let Err(e) = this.open_file(&file, None, false, window, cx) {
                                        this.settings_error = Some(e);
                                    }
                                    cx.notify();
                                }))
                                .child(w::show()),
                        ),
                    ("settings-notice", n.id),
                    crate::motion::FADE,
                )
            });
        Some(
            div()
                .pb(px(8.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(track)
                .children(created)
                .children(self.settings_problem().map(|e| status_line(e, true).px(px(2.)))),
        )
    }

    /// The line under a row's name about where its value comes from (`key` as in settings.json):
    /// "Ghostty", the project name with Revert for a project value, "All projects only" for a key a
    /// project file cannot hold while saving to the project, or a short notice after a save.
    fn scope_tag(&self, key: &'static str, cx: &Context<Self>) -> Option<AnyElement> {
        use scope_words as w;
        if ACTIONS.contains(&key) {
            return None;
        }
        let line = || {
            div()
                .min_w(px(0.))
                .flex()
                .items_center()
                .gap(px(5.))
                .text_size(px(theme::TEXT_CAPTION))
        };
        let notice = self
            .settings_notice
            .as_ref()
            .filter(|n| n.key.as_deref() == Some(key));
        // Ghostty 값으로 채운 줄. cozzle에서 정한 값(이 프로젝트 포함)이 있으면 이 표시는 없다.
        if self.shown().from_ghostty.contains(key) && notice.is_none() {
            return Some(
                line()
                    .text_color(theme::accent())
                    .child(icon("square-terminal", 12., theme::accent()))
                    .child("Ghostty")
                    .into_any_element(),
            );
        }
        let ws = self.workspaces.get(self.active_workspace)?;
        // A policy-fixed row already says so; neither file decides its value.
        if crate::policy::current().locks(key) {
            return None;
        }
        let overridden = ws.settings.has(key);
        if !overridden && notice.is_none() {
            let all_only =
                ws.save_target == settings::SaveTarget::Project && settings::user_only(key);
            return all_only.then(|| caption(w::all_only()).into_any_element());
        }
        let text = |text: &'static str| match notice {
            Some(n) => crate::motion::appear(
                div().child(text),
                ("settings-notice", n.id),
                crate::motion::FADE,
            )
            .into_any_element(),
            None => div().child(text).into_any_element(),
        };
        if !overridden {
            return notice.map(|n| {
                line()
                    .text_color(theme::text_secondary())
                    .child(text(n.text))
                    .into_any_element()
            });
        }
        // An overridden row names the project it applies to, with Revert back to your setting.
        let id = format!("settings-reset-{key}");
        let reset = div()
            .id(SharedString::from(id.clone()))
            .flex_shrink_0()
            .px(px(4.))
            .rounded(px(4.))
            .text_color(theme::text_secondary())
            .hover(|d| d.bg(theme::control_hover()).text_color(theme::text()))
            .tooltip(tip(w::reset()));
        let name: SharedString = ws.name.clone().into();
        Some(
            line()
                .text_color(theme::accent())
                // A folder icon, not a colored dot, marks a value this project sets (status-dots.md).
                .child(icon("folder", 12., theme::accent()))
                .child(match notice {
                    Some(n) => text(n.text),
                    None => div().min_w(px(0.)).truncate().child(name).into_any_element(),
                })
                .child(
                    focusable(reset, &self.settings_focus(&id, cx))
                        .child(w::revert())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.reset_workspace_setting(key, cx)
                        })),
                )
                .into_any_element(),
        )
    }
}

impl CozzleApp {
    /// Before Settings is drawn: the agent rules fields for all workspaces and for the one in view.
    /// Each field saves when the user leaves it, into the scope it was made for.
    pub(super) fn prepare_rules_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel != Panel::Settings {
            return;
        }
        let root = self.workspaces.get(self.active_workspace).map(|ws| ws.root.clone());
        for scope in [None, root] {
            if self.rules_inputs.contains_key(&scope) {
                continue;
            }
            let saved = self.saved_rules(scope.as_deref());
            let input = cx.new(|cx| {
                gpui_kit::component::input::TextareaState::new(window, cx)
                    .auto_grow(3, 12)
                    .placeholder(tr("app.settings.agent_rules_placeholder"))
                    .default_value(saved)
            });
            let at = scope.clone();
            cx.subscribe(&input, move |this, input, event, cx| {
                if !matches!(event, InputEvent::Blur) {
                    return;
                }
                let typed = input.read(cx).value().to_string();
                if typed.trim().chars().count() > settings::MAX_AGENT_RULES {
                    let max = settings::MAX_AGENT_RULES.to_string();
                    this.settings_error = Some(tr_args("app.settings.agent_rules_too_long", &[("max", &max)]));
                    cx.notify();
                    return;
                }
                let text = settings::rules_text(&serde_json::Value::from(typed));
                // Leaving the field without a change writes nothing.
                if text != this.saved_rules(at.as_deref()) {
                    this.settings_error = this.save_agent_rules(at.as_deref(), text, cx).err();
                }
            })
            .detach();
            self.rules_inputs.insert(scope, input);
        }
    }

    /// The saved agent rules for all workspaces (`root` None) or for one.
    pub(super) fn saved_rules(&self, root: Option<&Path>) -> String {
        match root {
            None => self.user_settings.agent_rules.clone(),
            Some(root) => self.user_settings.workspace_rules(root).to_owned(),
        }
    }

    /// Saves agent rules to the user file only, whatever the save target: a project file must never
    /// hold them. Agents started from now on get them; running ones keep what they were given.
    pub(super) fn save_agent_rules(&mut self, root: Option<&Path>, text: String, cx: &mut Context<Self>) -> Result<(), String> {
        let (key, value) = match root {
            None => ("agentRules", serde_json::Value::from(text)),
            Some(root) => {
                let mut all = self.user_settings.workspace_agent_rules.clone();
                if text.is_empty() {
                    all.remove(&settings::rules_key(root));
                } else {
                    all.insert(settings::rules_key(root), text);
                }
                ("workspaceAgentRules", serde_json::json!(all))
            }
        };
        let before = self.user_settings.clone();
        let changes = std::collections::BTreeMap::from([(key.to_owned(), value)]);
        self.save_changes(self.active_workspace, settings::SaveTarget::All, changes, cx);
        if let Some(error) = self.settings_error.clone() {
            // Nothing was written, so the values in use go back too.
            self.user_settings = before;
            self.apply_settings(cx);
            return Err(error);
        }
        Ok(())
    }

    /// Puts rules saved elsewhere (the `cozzle` command) into their Settings field.
    pub(super) fn show_rules(&mut self, root: Option<&Path>, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = self.rules_inputs.get(&root.map(Path::to_path_buf)) {
            input.update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
        }
    }
}

/// 단축키 목록. `query`가 있으면 이름이나 키에 그 말이 든 것만.
fn shortcut_rows(query: Option<&str>) -> Vec<(String, String)> {
    shortcuts::list()
        .into_iter()
        .chain(code_editor::key_list())
        .filter(|(label, keys)| {
            query
                .is_none_or(|q| label.to_lowercase().contains(q) || keys.to_lowercase().contains(q))
        })
        .collect()
}

fn shortcut_card(rows: Vec<(String, String)>) -> Div {
    group().children(rows.into_iter().map(|(label, keys)| {
        div()
            .min_h(px(28.))
            .px(px(10.))
            .py(px(4.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .text_size(px(theme::TEXT_SMALL))
                    .text_color(theme::text_secondary())
                    .child(label),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(6.))
                    .rounded(px(4.))
                    .bg(theme::selection())
                    .text_size(px(theme::TEXT_CAPTION))
                    .child(keys),
            )
    }))
}

/// 포커스 손잡이 묶음. 설정 화면의 컨트롤 이름으로 찾는다.
pub(super) type SettingsFocus = std::cell::RefCell<HashMap<String, FocusHandle>>;

/// One row per agent in the `agent_cli` table: what cozzle supports for it, and whether it is installed.
fn agents_rows() -> Div {
    use crate::agent_cli::{ALL, Attention, Guide};
    // ponytail: looked up once per run; an agent installed while cozzle runs shows after a restart.
    static FOUND: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    let found = FOUND.get_or_init(|| {
        ALL.iter()
            .map(|c| crate::agent_bin::find(c.id).is_some())
            .collect()
    });
    div().flex().flex_col().children(ALL.iter().zip(found).map(|(c, found)| {
        // cozzle's own hooks report working, waiting and finished exactly; the rest is estimated.
        let status = if c.hooks == crate::agent_cli::Hooks::None && c.deep.is_none() {
            "app.settings.agent_feature.status"
        } else {
            "app.settings.agent_feature.hooks"
        };
        let mut features = vec![tr(status)];
        if c.attention != Attention::Activity {
            features.push(tr("app.settings.agent_feature.notify"));
        }
        if c.deep.is_some() || !c.resume.is_empty() {
            features.push(tr("app.settings.agent_feature.resume"));
        }
        if c.guide != Guide::None {
            features.push(tr("app.settings.agent_feature.guide"));
        }
        if c.deep.is_some() || c.skip.is_some() {
            features.push(tr("app.settings.agent_feature.skip"));
        }
        let label = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(c.label)
            .child(caption(features.join(" · ")));
        let state = caption(if *found {
            tr("app.settings.codex_skill_current")
        } else {
            tr("app.settings.agents_missing")
        });
        row_frame(SharedString::from(format!("agent-{}", c.id)), None, label, state)
    }))
}

#[cfg(test)]
mod tests {
    // `super::*`는 gpui의 `test` 속성까지 들여와 `#[test]`가 끝없이 펼쳐진다.
    use super::{ACTIONS, SECTIONS, Settings, SettingsTab, matching};

    /// 표의 모든 설정 키는 실제 settings.json 키여야 한다(동작 줄은 빼고).
    #[test]
    fn every_row_is_a_real_setting() {
        let all = Settings::default().to_json();
        for section in SECTIONS {
            for (key, _) in section.rows {
                if ACTIONS.contains(key) {
                    continue;
                }
                let value = match key.split_once('.') {
                    Some((outer, inner)) => all.get(outer).and_then(|v| v.get(inner)),
                    None => all.get(*key),
                };
                assert!(value.is_some(), "{key} is not a settings key");
            }
        }
    }

    /// 찾기는 화면 이름이 아니라 키로도 맞는다(대소문자 무시).
    #[test]
    fn search_matches_keys() {
        let keys: Vec<_> = matching("FONTSIZE")
            .into_iter()
            .map(|(_, k, _)| k)
            .collect();
        assert_eq!(keys, ["terminalFontSize"]);
        let zoom = matching("browser.zoom");
        assert_eq!(zoom.len(), 1);
        assert_eq!(zoom[0].0, SettingsTab::Browser);
        assert!(matching("no-such-setting-xyz").is_empty());
        let scroll = matching("ScrollMultiplier");
        assert_eq!(scroll.len(), 1);
        assert_eq!(scroll[0].0, SettingsTab::Terminal);
    }

    /// 범위 컨트롤은 설정 파일 값이 있는 분류에만.
    #[test]
    fn scope_only_on_file_backed_pages() {
        let scoped: Vec<_> = SettingsTab::ALL
            .into_iter()
            .filter(|t| t.has_scope())
            .collect();
        assert_eq!(
            scoped,
            [
                SettingsTab::General,
                SettingsTab::Agent,
                SettingsTab::Terminal,
                SettingsTab::Browser
            ]
        );
    }
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::{Bounds, Pixels, TestAppContext, VisualTestContext, point, px};
    use serde_json::Value;

    use super::super::test_ui::{self, AppWindow};
    use super::SettingsTab;
    use crate::shortcuts::ShowSettings;

    /// The user settings file the app wrote (the test's stand-in for `~/.config/cozzle`).
    fn user_file() -> Value {
        let text = std::fs::read_to_string(test_ui::config_dir().join("settings.json"))
            .expect("settings file exists");
        crate::settings::parse_jsonc(&text).expect("valid settings")
    }

    /// Opens Settings on `tab` and returns the window.
    fn settings_on(cx: &mut TestAppContext, repo: &test_ui::Repo, tab: SettingsTab) -> AppWindow {
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.dispatch(cx, ShowSettings);
        app.act(cx, |a, _, cx| {
            a.settings_tab = tab;
            cx.notify();
        });
        app
    }

    /// Focuses the settings control `id` and presses `key` on it, as a keyboard user would.
    fn press(app: &AppWindow, cx: &mut TestAppContext, id: &str, key: &str) {
        app.act(cx, |a, window, cx| {
            let focus = a.settings_focus(id, cx);
            focus.focus(window, cx);
        });
        app.press(cx, key);
    }

    #[gpui_kit::test]
    fn space_on_a_switch_saves_it_to_the_user_file(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("settings-switch");
        let app = settings_on(cx, &repo, SettingsTab::General);
        assert!(!app.read(cx, |a, _| a.settings.editor_vim_mode));
        press(&app, cx, "editorVimMode", "space");
        assert_eq!(user_file()["editorVimMode"], true);
        assert!(app.read(cx, |a, _| a.settings.editor_vim_mode));
        press(&app, cx, "editorVimMode", "enter");
        assert_eq!(user_file()["editorVimMode"], false);
    }

    #[gpui_kit::test]
    fn font_size_stepper_moves_one_point_each_press(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("settings-stepper");
        let app = settings_on(cx, &repo, SettingsTab::Terminal);
        let before = app.read(cx, |a, _| a.settings.terminal_font_size);
        press(&app, cx, "terminalFontSize-up", "space");
        press(&app, cx, "terminalFontSize-up", "space");
        press(&app, cx, "terminalFontSize-down", "space");
        assert_eq!(app.read(cx, |a, _| a.settings.terminal_font_size), before + 1.);
        assert_eq!(user_file()["terminalFontSize"].as_f64(), Some(f64::from(before + 1.)));
    }

    #[gpui_kit::test]
    fn choice_row_opens_a_menu_and_arrow_keys_pick_a_value(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("settings-choice");
        let app = settings_on(cx, &repo, SettingsTab::Terminal);
        let before = app.read(cx, |a, _| a.settings.font_weight);
        press(&app, cx, "terminalFontWeight", "enter");
        assert!(app.read(cx, |a, _| a.menu.is_some()), "Enter opens the choices");
        // The first Down reaches the first choice (the current one), the second the next.
        app.keys(cx, "down down enter");
        assert!(app.read(cx, |a, _| a.menu.is_none()));
        let after = app.read(cx, |a, _| a.settings.font_weight);
        assert_eq!((before, after), ("normal", "light"));
        assert_eq!(user_file()["terminalFontWeight"], after);
    }

    #[gpui_kit::test]
    fn escape_closes_a_choice_menu_without_saving(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("settings-choice-esc");
        let app = settings_on(cx, &repo, SettingsTab::Terminal);
        press(&app, cx, "terminalFontWeight", "enter");
        app.keys(cx, "down escape");
        assert!(app.read(cx, |a, _| a.menu.is_none()));
        assert!(user_file().get("terminalFontWeight").is_none());
    }

    #[gpui_kit::test]
    fn project_target_writes_the_project_file_and_leaves_the_user_file(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("settings-project");
        let app = settings_on(cx, &repo, SettingsTab::General);
        press(&app, cx, "settings-save-Project", "space");
        press(&app, cx, "editorInlineBlame", "space");
        let project = std::fs::read_to_string(repo.work.join(".cozzle/settings.json"))
            .expect("project file was created");
        let project = crate::settings::parse_jsonc(&project).expect("valid project file");
        let blame = app.read(cx, |a, _| a.settings.editor_inline_blame);
        assert_eq!(project["editorInlineBlame"], blame);
        assert!(user_file().get("editorInlineBlame").is_none());
        assert!(app.read(cx, |a, _| a.settings_notice.is_some()), "says the file was created");
    }

    #[gpui_kit::test]
    fn a_broken_user_file_is_never_overwritten(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("settings-broken");
        let broken = "{ \"editorVimMode\": tru";
        let app = test_ui::open_app_with(cx, &[&repo.work], broken);
        assert!(app.read(cx, |a, _| a.user_file_error.is_some()));
        app.dispatch(cx, ShowSettings);
        press(&app, cx, "editorVimMode", "space");
        let text = std::fs::read_to_string(test_ui::config_dir().join("settings.json")).unwrap();
        assert_eq!(text, broken);
        assert!(app.read(cx, |a, _| a.settings_error.is_some()), "the refusal is shown");
    }

    #[gpui_kit::test]
    fn search_shows_rows_from_other_categories(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("settings-search");
        let app = settings_on(cx, &repo, SettingsTab::General);
        let drawn = |app: &AppWindow, cx: &mut TestAppContext| {
            app.read(cx, |a, _| a.settings_focus.borrow().contains_key("keepAwake"))
        };
        assert!(!drawn(&app, cx), "the Agent page was never shown");
        app.act(cx, |a, window, cx| {
            a.settings_search.update(cx, |s, cx| s.set_value("awake", window, cx));
        });
        assert!(drawn(&app, cx));
        press(&app, cx, "keepAwake", "space");
        assert_eq!(user_file()["keepAwake"], true);
    }

    #[gpui_kit::test]
    fn picking_a_category_clears_the_search(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("settings-nav");
        let app = settings_on(cx, &repo, SettingsTab::General);
        app.act(cx, |a, window, cx| {
            a.settings_search.update(cx, |s, cx| s.set_value("font", window, cx));
        });
        press(&app, cx, "settings-nav-2", "space");
        assert_eq!(app.read(cx, |a, _| a.settings_tab), SettingsTab::Terminal);
        assert_eq!(app.read(cx, |a, cx| a.settings_query(cx)), "");
    }

    #[gpui_kit::test]
    fn advanced_section_opens_and_closes(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("settings-advanced");
        let app = settings_on(cx, &repo, SettingsTab::Terminal);
        press(&app, cx, "settings-advanced-Terminal", "space");
        assert!(app.read(cx, |a, _| a.settings_advanced.contains(&SettingsTab::Terminal)));
        assert!(app.read(cx, |a, _| a.settings_focus.borrow().contains_key("terminalScrollback")), "its rows are drawn");
        press(&app, cx, "settings-advanced-Terminal", "space");
        assert!(!app.read(cx, |a, _| a.settings_advanced.contains(&SettingsTab::Terminal)));
    }

    #[gpui_kit::test]
    fn each_category_button_shows_its_page(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("settings-pages");
        let app = settings_on(cx, &repo, SettingsTab::General);
        // The Browser page reads saved logins, so it is left out.
        for (i, tab) in SettingsTab::ALL.into_iter().enumerate() {
            if tab == SettingsTab::Browser {
                continue;
            }
            press(&app, cx, &format!("settings-nav-{i}"), "space");
            assert_eq!(app.read(cx, |a, _| a.settings_tab), tab);
        }
    }

    #[gpui_kit::test]
    fn the_agent_page_draws_its_rows(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("settings-agent-page");
        let app = settings_on(cx, &repo, SettingsTab::Agent);
        assert!(app.read(cx, |a, _| a.settings_focus.borrow().contains_key("keepAwake")));
    }

    /// The whole life of the optional engine on its settings row and in `browser engine`, with a fake
    /// engine and a server that does not exist.
    #[cfg(chromium)]
    #[gpui_kit::test]
    fn the_engine_row_follows_the_download_its_age_and_the_removal(cx: &mut TestAppContext) {
        use crate::cef_store;
        use std::sync::atomic::Ordering;
        use std::time::Duration;
        let name = concat!(module_path!(), "::the_engine_row_follows_the_download_its_age_and_the_removal");
        let Some(home) = crate::test_home::isolated(name) else { return };
        let repo = test_ui::Repo::new("settings-engine");
        let app = settings_on(cx, &repo, SettingsTab::General);
        app.act(cx, |a, window, cx| {
            a.settings_search.update(cx, |s, cx| s.set_value(super::CHROMIUM, window, cx));
        });
        let engine = |cx: &mut TestAppContext| app.command(cx, None, &["browser", "engine"]).unwrap();
        let shows = |cx: &mut TestAppContext, id: &str| {
            app.act(cx, |a, _, _| a.settings_focus.borrow_mut().clear());
            test_ui::settle(cx, app.window);
            app.read(cx, |a, _| a.settings_focus.borrow().contains_key(id))
        };
        let choose = |cx: &mut TestAppContext, engine: &'static str| {
            app.act(cx, move |a, _, cx| a.change_settings(cx, |s| s.browser.engine = engine));
        };
        let finish = |cx: &mut TestAppContext| {
            let deadline = std::time::Instant::now() + Duration::from_secs(60);
            while cef_store::is_busy() {
                assert!(std::time::Instant::now() < deadline, "the download does not end");
                std::thread::sleep(Duration::from_millis(20));
            }
            cx.executor().advance_clock(Duration::from_secs(1));
            test_ui::settle(cx, app.window);
        };
        let alerts = |cx: &mut TestAppContext| app.read(cx, |a, _| a.alerts.len());

        assert_eq!(engine(cx)["state"], "missing");
        assert!(!shows(cx, "chromium-download"), "nobody asked for Chromium");
        choose(cx, "chromium");
        assert!(shows(cx, "chromium-download"));
        press(&app, cx, "chromium-download", "space");
        finish(cx);
        assert_eq!(engine(cx)["state"], "failed");
        assert_eq!(alerts(cx), 1, "the user hears of the failure");

        // Downloading again finds the engine in place. From the command it needs the user.
        cef_store::pretend_installed();
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let answer = app.command_later(cx, Some(tab), &["browser", "engine", "install"]);
        let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
        app.act(cx, move |a, _, cx| a.answer_ask(seq, crate::agent_ask::Choice::Allow, cx));
        test_ui::settle(cx, app.window);
        assert!(answer.try_recv().expect("answered").is_ok());
        finish(cx);
        assert_eq!(engine(cx)["state"], "restart");
        assert!(engine(cx)["licenses"].as_str().is_some_and(|file| file.starts_with(home.to_str().unwrap())));
        choose(cx, "system");
        assert_eq!(engine(cx)["state"], "installed");
        assert!(shows(cx, "chromium-remove") && !shows(cx, "chromium-download"));

        // The age is looked at every day, also while the app runs.
        choose(cx, "chromium");
        app.act(cx, |a, _, cx| a.check_chromium(cx));
        cef_store::TEST_DAYS.store(35, Ordering::Relaxed);
        assert_eq!(engine(cx)["outdated"], true);
        cx.executor().advance_clock(Duration::from_secs(1));
        test_ui::settle(cx, app.window);
        let before = alerts(cx);
        cef_store::TEST_DAYS.store(60, Ordering::Relaxed);
        cx.executor().advance_clock(Duration::from_secs(1));
        test_ui::settle(cx, app.window);
        assert_eq!(engine(cx)["state"], "outdated");
        assert_eq!(alerts(cx), before + 1, "the user hears why the tabs change");
        cef_store::TEST_DAYS.store(0, Ordering::Relaxed);

        assert!(shows(cx, "chromium-remove"));
        press(&app, cx, "chromium-remove", "space");
        assert_eq!((&engine(cx)["state"], &engine(cx)["engine"]), (&"missing".into(), &"system".into()));
        assert!(!cef_store::had_engine());

        // An update of cozzle needs another engine version and gets it without being asked.
        let older = home.join("Library/Application Support/cozzle/chromium-engine/157.0.0");
        std::fs::create_dir_all(older).unwrap();
        app.act(cx, |a, _, cx| a.check_chromium(cx));
        assert!(!cef_store::is_busy(), "not while Chromium is off");
        choose(cx, "chromium");
        app.act(cx, |a, _, cx| a.check_chromium(cx));
        assert_ne!(cef_store::work(), cef_store::Work::Idle);
        finish(cx);
        assert_eq!(engine(cx)["state"], "failed");
    }

    /// The value of `key` in the user file (`browser.zoom` is nested).
    fn saved(key: &str) -> Value {
        let file = user_file();
        match key.split_once('.') {
            Some((outer, inner)) => file[outer][inner].clone(),
            None => file[key].clone(),
        }
    }

    /// Rows whose control is a text field or a font list, which Space and Enter do not change.
    const TYPED_ROWS: &[&str] = &["agentRules", "workspaceAgentRules", "containerImage", "terminalFont", "terminalShellArgs", "browser.startPage"];

    #[gpui_kit::test]
    fn every_switch_choice_and_stepper_saves_from_the_keyboard(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("settings-every-row");
        let app = settings_on(cx, &repo, SettingsTab::General);
        let mut unchanged = Vec::new();
        for (key, _) in super::SECTIONS.iter().flat_map(|s| s.rows) {
            // The language changes every test's text; system-only rows are not drawn elsewhere.
            let shown_here = !matches!(*key, "notificationSound" | "notificationGrouping" if !cfg!(target_os = "macos"))
                && !matches!(*key, "browserSafeRendering" if !cfg!(target_os = "linux"))
                && !matches!(*key, "browser.engine" if !crate::chromium_engine::IS_AVAILABLE);
            if super::ACTIONS.contains(key) || *key == "language" || !shown_here {
                continue;
            }
            // Found by its key, so pages that read saved logins are never drawn.
            app.act(cx, |a, window, cx| {
                a.settings_search.update(cx, |s, cx| s.set_value(*key, window, cx));
            });
            let before = saved(key);
            let up = format!("{key}-up");
            if app.read(cx, |a, _| a.settings_focus.borrow().contains_key(&up)) {
                press(&app, cx, &up, "space");
            } else {
                press(&app, cx, key, "enter");
                if app.read(cx, |a, _| a.menu.is_some()) {
                    // The first choice, or the second when the first is the current value.
                    app.keys(cx, "down enter");
                    if saved(key) == before {
                        press(&app, cx, key, "enter");
                        app.keys(cx, "down down enter");
                    }
                }
            }
            if saved(key) == before {
                unchanged.push(*key);
            }
        }
        // With no /etc/shells (Windows) the shell menu offers only the login shell, so it stays put.
        let mut expected = TYPED_ROWS.to_vec();
        if crate::app::system_shells().is_empty() {
            let next = expected.iter().position(|key| *key == "terminalShellArgs").expect("a typed row");
            expected.insert(next, "terminalShell");
        }
        // Tests have no open vault, and only an open one takes the choice.
        expected.push("browser.loginVaultLock");
        assert_eq!(unchanged, expected);
    }

    /// Labels of checked and unchecked rows start at the same place, and the menu hangs below the value
    /// it changes, however the row was pressed.
    #[gpui_kit::test]
    fn a_choice_menu_opens_below_its_value_with_labels_in_line(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("settings-menu-place");
        let app = settings_on(cx, &repo, SettingsTab::General);
        app.act(cx, |a, window, cx| {
            a.settings_search.update(cx, |s, cx| s.set_value("updateHour", window, cx));
        });
        let drawn = |cx: &mut TestAppContext, name: &'static str| {
            test_ui::DRAWN.with_borrow_mut(|drawn| drawn.clear());
            test_ui::settle(cx, app.window);
            test_ui::DRAWN.with_borrow(|drawn| drawn.get(name).copied()).unwrap_or_else(|| panic!("{name} is not drawn"))
        };
        let value = drawn(cx, "settings-value-updateHour");
        for by_keyboard in [true, false] {
            if by_keyboard {
                press(&app, cx, "updateHour", "enter");
            } else {
                let mut cx = VisualTestContext::from_window(app.window, cx);
                cx.simulate_click(value.center() - point(px(120.), px(0.)), Default::default());
            }
            test_ui::settle(cx, app.window);
            assert!(app.read(cx, |a, _| a.menu.is_some()), "by_keyboard: {by_keyboard}");
            // Marks lie inside the border, which is 1 wide.
            let menu = drawn(cx, "menu").dilate(px(1.));
            assert!(value.bottom() <= menu.top(), "{menu:?} covers {value:?}");
            assert_eq!(menu.right(), value.right());
            assert_eq!(drawn(cx, "menu-label-0").left(), drawn(cx, "menu-label-1").left());
            app.act(cx, |a, _, cx| a.close_menu(cx));
        }
        let is_full_width = |description: Bounds<Pixels>, value: Bounds<Pixels>| {
            value.bottom() <= description.top() && description.right() == value.right()
        };
        assert!(is_full_width(drawn(cx, "settings-below-updateHour"), value));
        // Tests have no open vault, so this row is locked.
        app.act(cx, |a, window, cx| {
            a.settings_search.update(cx, |s, cx| s.set_value("browser.loginVaultLock", window, cx));
        });
        let value = drawn(cx, "settings-value-browser.loginVaultLock");
        assert!(is_full_width(drawn(cx, "settings-below-browser.loginVaultLock"), value));
    }

    /// A text field narrows, then moves below its label, before the label gets narrower than a word.
    #[gpui_kit::test]
    fn a_text_field_row_keeps_its_label_readable(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("settings-field-width");
        let app = settings_on(cx, &repo, SettingsTab::General);
        app.act(cx, |a, window, cx| {
            a.settings_search.update(cx, |s, cx| s.set_value("containerImage", window, cx));
        });
        let drawn = |cx: &mut TestAppContext, width: f32, name: &str| {
            app.act(cx, |a, _, cx| {
                a.inspector_width = width;
                cx.notify();
            });
            test_ui::DRAWN.with_borrow_mut(|drawn| drawn.clear());
            test_ui::settle(cx, app.window);
            let name = format!("settings-{name}-containerImage");
            test_ui::DRAWN.with_borrow(|drawn| drawn.get(&name).copied()).unwrap_or_else(|| panic!("{name} is not drawn"))
        };
        let one_line = drawn(cx, super::super::SIDE_MAX, "label").size.height;
        assert_eq!(drawn(cx, super::super::SIDE_MAX, "field").size.width, px(220.));
        for width in [super::super::INSPECTOR_MIN, 360., 440.] {
            let (row, label, field) =
                (drawn(cx, width, "row"), drawn(cx, width, "label"), drawn(cx, width, "field"));
            assert!(label.size.width >= px(super::LABEL_MIN_W), "{width}: label {label:?}");
            assert!(field.size.width <= px(220.), "{width}: field {field:?}");
            assert!(field.right() <= row.right(), "{width}: field {field:?} leaves {row:?}");
            let is_beside = field.left() >= label.right();
            let is_below = field.top() >= label.bottom();
            assert!(is_beside || is_below, "{width}: field {field:?} covers label {label:?}");
            // Beside the field the label stays on one line, so it never breaks inside a word.
            assert!(!is_beside || label.size.height == one_line, "{width}: label wraps {label:?}");
        }
    }

    /// The settings file changes only after the vault took the choice.
    #[gpui_kit::test]
    fn a_locked_vault_refuses_a_new_auto_lock(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let repo = test_ui::Repo::new("settings-vault-lock");
        let app = settings_on(cx, &repo, SettingsTab::Browser);
        let before = saved("browser.loginVaultLock");
        app.act(cx, |a, _, cx| a.set_vault_lock(super::VaultLock::Quit, cx));
        test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.settings_error.is_some()));
        assert_eq!(saved("browser.loginVaultLock"), before);
        assert_eq!(app.read(cx, |a, _| a.settings.browser.login_vault_lock), super::VaultLock::Min15);
    }

    /// What the user picks in the menu counts at once and is saved.
    #[gpui_kit::test]
    fn a_step_for_removals_is_picked_from_the_menu(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("settings-removals");
        let app = settings_on(cx, &repo, SettingsTab::Agent);
        for step in [super::Removals::Ask, super::Removals::Wider, super::Removals::Basic] {
            app.act(cx, |a, _, cx| a.set_removals(step, cx));
            assert_eq!(app.read(cx, |a, _| a.settings.removals_in_use()), step);
            assert_eq!(saved("bypassRemovals"), step.name());
        }
        press(&app, cx, "bypassRemovals", "enter");
        test_ui::settle(cx, app.window);
        assert!(app.read(cx, |a, _| a.menu.is_some()));
    }
}
