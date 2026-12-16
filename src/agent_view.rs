//! Right panel Agent, laid out like Settings: a left rail of configuration sections with Sessions
//! at the bottom, a search field, a tab for each agent found here (`agent_config::tabs`), then the
//! section's items in cards by scope.

use super::*;
use crate::agent_config::{Scope, Section, Tool, text};

/// Card order inside a section.
const SCOPES: [Scope; 5] = [
    Scope::Project,
    Scope::Parent,
    Scope::User,
    Scope::Managed,
    Scope::Plugin,
];

fn section_icon(section: Section) -> &'static str {
    match section {
        Section::Instructions => "file-text",
        Section::Rules => "list-checks",
        Section::Skills => "sparkles",
        Section::Commands => "square-slash",
        Section::Subagents => "users",
        Section::Mcp => "plug",
        Section::Hooks => "sliders-horizontal",
    }
}

/// A session of `tool` whose title, folder or branch contains `query` (any case; empty matches).
pub(super) fn session_matches(session: &Session, tool: Tool, query: &str) -> bool {
    let query = query.to_lowercase();
    session.agent == tool.0
        && (query.is_empty()
            || [Some(&session.title), Some(&session.workspace), session.branch.as_ref()]
                .into_iter()
                .flatten()
                .any(|field| field.to_lowercase().contains(&query)))
}

/// Section title with its count in a lighter weight.
fn section_title(label: &'static str, count: usize) -> Div {
    div()
        .px(px(13.))
        .pb(px(4.))
        .flex()
        .items_baseline()
        .gap(px(6.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label)
        .child(
            div()
                .text_size(px(theme::TEXT_CAPTION))
                .font_weight(FontWeight::NORMAL)
                .text_color(theme::text_muted())
                .child(count.to_string()),
        )
}

/// The panel without any agent: what is missing and how to get a tab.
fn no_agents() -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .px(px(16.))
        .text_center()
        .child(icon("bot", 22., theme::text_muted()))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(tr("agent.tabs.empty")),
        )
        .child(
            div()
                .text_size(px(theme::TEXT_SMALL))
                .text_color(theme::text_secondary())
                .child(tr("agent.tabs.empty_hint")),
        )
}

impl CozzleApp {
    fn agent_query(&self, cx: &App) -> String {
        self.agent_search.read(cx).value().trim().to_owned()
    }

    pub(super) fn pick_agent_section(
        &mut self,
        section: AgentSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.agent_section = section;
        self.agent_search
            .update(cx, |s, cx| s.set_value("", window, cx));
        match section {
            AgentSection::Sessions => self.reload_sessions(cx),
            AgentSection::Config(_) => self.reload_agent_config(cx),
        }
        cx.notify();
    }

    /// The agent the panel shows: the picked one while it has a tab, else the first tab.
    pub(super) fn shown_agent(&self) -> Option<Tool> {
        self.agent_tool
            .filter(|tool| self.agent_tabs.contains(tool))
            .or_else(|| self.agent_tabs.first().copied())
    }

    /// Agents running in a tab of any workspace.
    pub(super) fn open_agents(&self, cx: &App) -> Vec<Tool> {
        self.workspaces
            .iter()
            .flat_map(|ws| &ws.tabs)
            .filter_map(|tab| Self::terminal_cli(tab.terminal.as_ref()?, cx))
            .map(|cli| Tool(cli.id))
            .collect()
    }

    pub(super) fn render_agent(&self, cx: &Context<Self>) -> AnyElement {
        if self.agent_config.is_none() {
            return note(text::loading()).into_any_element();
        }
        let Some(tool) = self.shown_agent() else {
            return no_agents().into_any_element();
        };
        let query = self.agent_query(cx);
        let wide = self.inspector_width >= 440.;
        let rail_button = |id: &str, icon_name, label, pick: AgentSection| {
            self.rail_button(id, icon_name, label, self.agent_section == pick, wide, cx)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.pick_agent_section(pick, window, cx)
                }))
        };
        let rail = div()
            .flex_shrink_0()
            .w(px(if wide { 148. } else { 32. }))
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(Section::ALL.into_iter().enumerate().map(|(i, section)| {
                rail_button(
                    &format!("agent-nav-{i}"),
                    section_icon(section),
                    section.label(),
                    AgentSection::Config(section),
                )
            }))
            .child(div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(theme::border()))
            .child(rail_button(
                "agent-nav-sessions",
                "clock",
                tr("app.agent_tab.sessions"),
                AgentSection::Sessions,
            ));

        let (title, count, body) = match self.agent_section {
            AgentSection::Sessions => {
                let count = self
                    .sessions
                    .iter()
                    .filter(|s| session_matches(s, tool, &query))
                    .count();
                let body = self.render_sessions(tool, &query, cx).into_any_element();
                (tr("app.agent_tab.sessions"), count, body)
            }
            AgentSection::Config(section) => {
                let (count, body) = self.render_agent_section(tool, section, &query, cx);
                (section.label(), count, body.into_any_element())
            }
        };
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .gap(px(6.))
            .pt(px(4.))
            .child(rail)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        Input::new(&self.agent_search)
                            .prefix(icon("search", 13., theme::text_muted())),
                    )
                    .child(self.render_tool_switch(tool, cx))
                    .child(
                        div()
                            .id("agent-scroll")
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .child(section_title(title, count))
                            .child(body),
                    ),
            )
            .into_any_element()
    }

    /// One tab per agent, wrapped onto more lines when the panel is narrow so that every name stays
    /// readable.
    fn render_tool_switch(&self, shown: Tool, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(theme::RADIUS_CONTROL + 1.))
            .bg(theme::segment_track())
            .children(self.agent_tabs.iter().map(|&tool| {
                let on = tool == shown;
                let id = format!("agent-tool-{}", tool.0);
                let tab = div()
                    .id(SharedString::from(id.clone()))
                    .flex_grow(1.)
                    .px(px(8.))
                    .h(px(theme::CONTROL_H))
                    .whitespace_nowrap()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(theme::RADIUS_CONTROL - 1.))
                    .text_size(px(theme::TEXT_SMALL))
                    .text_color(if on {
                        theme::text()
                    } else {
                        theme::text_secondary()
                    })
                    .cursor_pointer()
                    .when(on, |s| {
                        s.bg(theme::segment_on()).font_weight(FontWeight::MEDIUM)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.agent_tool = Some(tool);
                        cx.notify();
                    }))
                    .child(tool.label());
                settings_view::focusable(tab, &self.settings_focus(&id, cx))
            }))
    }

    /// The section's rows (and how many) in one card per scope.
    fn render_agent_section(
        &self,
        tool: Tool,
        section: Section,
        query: &str,
        cx: &Context<Self>,
    ) -> (usize, Div) {
        let Some((ws_root, items)) = &self.agent_config else {
            return (0, note(text::loading()));
        };
        let rows = agent_config::section_rows(items, tool, section, query);
        if rows.is_empty() {
            let empty = if query.is_empty() {
                text::empty()
            } else {
                tr("agent.config.no_match")
            };
            return (0, note(empty));
        }
        let count = rows.len();
        let label = section.label();
        let mut list = div().flex().flex_col();
        for scope in SCOPES {
            let of: Vec<_> = rows.iter().filter(|r| r.item.scope == scope).collect();
            if of.is_empty() {
                continue;
            }
            let mut card = group();
            for row in &of {
                let key = (tool, label, row.item.name.clone());
                let shadow_open = self.agent_shadow_open.contains(&key);
                let overrides = (!row.shadowed.is_empty()).then(|| key.clone());
                card = card.child(
                    self.agent_config_row(row.item, overrides, shadow_open, ws_root, cx)
                        .pl(px(10.)),
                );
                if shadow_open {
                    for item in &row.shadowed {
                        card = card.child(
                            self.agent_config_row(item, None, false, ws_root, cx)
                                .pl(px(22.))
                                .opacity(0.6),
                        );
                    }
                }
            }
            list = list
                .child(
                    group_label(text::scope(scope))
                        .flex()
                        .gap(px(6.))
                        .child(
                            div()
                                .font_weight(FontWeight::NORMAL)
                                .child(of.len().to_string()),
                        ),
                )
                .child(card);
        }
        (count, list)
    }
}
