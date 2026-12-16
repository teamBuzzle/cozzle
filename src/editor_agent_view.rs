//! The agent card at the bottom of an editor: "Fix with Agent" on a problem and "Ask Agent" on a
//! selection. Nothing is sent before the user's click; a change is applied only on Apply.

use super::*;
use gpui_kit::component::text::TextView;
use crate::editor_agent::{self as ea, DiffLine, Failure, Region, Reply, Request, Route};
use crate::sessions::Agent;

pub(super) enum CardState {
    /// Ask Agent: the question field is open.
    Question,
    /// More than one place to send to.
    Choose(Request),
    Running(Agent),
    /// Typed into a running session.
    Sent { agent: Agent, tab: usize },
    Answer(Reply),
    Failed(Failure),
}

pub(super) struct AgentCard {
    /// Editor tab the card belongs to.
    tab: usize,
    file: PathBuf,
    region: Region,
    routes: Vec<Route>,
    state: CardState,
}

impl CozzleApp {
    /// Claude Code and Codex sessions in terminal tabs of workspace `w`: the active tab first, then
    /// tabs shown in a pane, then the most recent tabs.
    pub(super) fn agent_sessions(&self, w: usize, cx: &App) -> Vec<(usize, Agent)> {
        let Some(ws) = self.workspaces.get(w) else {
            return Vec::new();
        };
        let mut found: Vec<(usize, usize, Agent)> = ws
            .tabs
            .iter()
            .enumerate()
            .rev()
            .filter_map(|(t, tab)| {
                Some((t, tab.id, Self::terminal_agent(tab.terminal.as_ref()?, cx)?))
            })
            .collect();
        found.sort_by_key(|(t, id, _)| (self.active_tab_id() != Some(*id), !self.is_shown(w, *t)));
        found.into_iter().map(|(_, id, agent)| (id, agent)).collect()
    }

    /// Design Mode in the browser tab `opener`: types the note into the workspace's first agent
    /// session, like "Ask Agent" does.
    pub(super) fn design_note(
        &mut self,
        opener: usize,
        design: &crate::browser::Design,
        cx: &mut Context<Self>,
    ) {
        let target = Some(crate::notify::Target::Tab(opener));
        let note = match design {
            crate::browser::Design::Blocked => {
                return self.alert_at(target, tr("browser.design.filled"), String::new(), false);
            }
            crate::browser::Design::Off => {
                return self.alert_at(target, tr("policy.off"), String::new(), false);
            }
            // A policy that arrived while Design Mode was on still stops the send.
            crate::browser::Design::Send(_) if !crate::policy::current().design_mode() => {
                return self.alert_at(target, tr("policy.off"), String::new(), false);
            }
            crate::browser::Design::Send(note) => note.clone(),
        };
        let Some((w, _)) = self.find_tab(opener) else { return };
        let Some((tab, agent)) = self.agent_sessions(w, cx).into_iter().next() else {
            return self.alert_at(target, tr("browser.design.no_agent"), String::new(), false);
        };
        if self.user_first(tab, cx) {
            return;
        }
        // Page data stays out of the log.
        crate::audit::event(
            self.workspaces.get(w).map(|ws| ws.root.as_path()),
            "browser.design",
            serde_json::json!({ "agent": format!("{agent:?}").to_lowercase(), "tab": tab }),
        );
        if let Some(terminal) = self.tab_ref(tab).and_then(|t| t.terminal.clone()) {
            terminal.update(cx, |state, cx| {
                crate::term_activity::paste_text(state, note, cx);
                crate::term_activity::send_text(state, "\r", cx);
            });
        }
    }

    fn open_agent_card(&mut self, request: Option<Request>, region: Region, window: &mut Window, cx: &mut Context<Self>) {
        let Some((tab, file)) = self
            .active_tab_id()
            .and_then(|id| Some((id, self.tab_ref(id)?.file.clone()?)))
        else {
            return;
        };
        let routes = ea::routes(&self.agent_sessions(self.active_workspace, cx), self.settings.editor_agent, |a| {
            crate::agent_bin::find(match a {
                Agent::Claude => "claude",
                Agent::Codex => "codex",
            })
            .is_some()
        });
        let state = match request {
            None => CardState::Question,
            Some(request) => CardState::Choose(request),
        };
        self.agent_card = Some(AgentCard {
            tab,
            file,
            region,
            routes,
            state,
        });
        match &self.agent_card.as_ref().map(|c| &c.state) {
            Some(CardState::Question) => {
                self.agent_input.update(cx, |input, cx| input.set_value("", window, cx));
                let focus = self.agent_input.read(cx).focus_handle(cx);
                focus.focus(window, cx);
            }
            _ => self.agent_send_first(window, cx),
        }
        cx.notify();
    }

    /// Says so and returns true when the agent in `tab` waits for the user's answer: the Enter after a pasted
    /// text would take the choice that is highlighted there.
    pub(super) fn user_first(&mut self, tab: usize, cx: &App) -> bool {
        let waits = self.awaits_user(tab, cx);
        if waits {
            self.alert_at(Some(crate::notify::Target::Tab(tab)), tr("app.agent.answer_first"), String::new(), false);
        }
        waits
    }

    /// Pastes `prompt` into the agent session of terminal tab `tab` and submits it.
    pub(super) fn type_into_session(&self, tab: usize, prompt: String, cx: &mut App) {
        if let Some(terminal) = self.tab_ref(tab).and_then(|t| t.terminal.clone()) {
            terminal.update(cx, |state, cx| {
                crate::term_activity::paste_text(state, prompt, cx);
                crate::term_activity::send_text(state, "\r", cx);
            });
        }
    }

    /// Sends diff comments on `file` as one message to the agent tab that last edited the file,
    /// or else the workspace's focused agent tab, and shows that tab. False when nothing took it.
    pub(super) fn send_diff_comments(
        &mut self,
        file: &Path,
        comments: &[ea::LineComment],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !crate::policy::current().editor_agent_actions() {
            self.alert(tr("policy.off"), String::new(), false);
            return false;
        }
        let real = dunce::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
        let has_agent = |this: &Self, tab: usize| {
            this.tab_ref(tab)
                .and_then(|t| Self::terminal_agent(t.terminal.as_ref()?, cx))
                .is_some()
        };
        let owner = [file, real.as_path()]
            .iter()
            .find_map(|p| self.ai.owners.get(*p).copied())
            .filter(|tab| has_agent(self, *tab));
        let Some(tab) = owner.or_else(|| self.agent_sessions(self.active_workspace, cx).first().map(|(tab, _)| *tab))
        else {
            self.alert(tr("app.git.no_agent"), String::new(), false);
            return false;
        };
        if self.user_first(tab, cx) {
            return false;
        }
        // Like the editor requests: what was sent where, not the code or the comments.
        crate::audit::event(
            self.workspaces.get(self.active_workspace).map(|ws| ws.root.as_path()),
            "diff.comments",
            serde_json::json!({
                "file": file.display().to_string(),
                "comments": comments.len(),
                "route": "session",
            }),
        );
        self.type_into_session(tab, ea::comments_prompt(file, comments), cx);
        if let Some((w, t)) = self.find_tab(tab) {
            self.select_tab(w, t);
            self.focus_active(window, cx);
        }
        cx.notify();
        true
    }

    /// With a single place to send to, the click that opened the card sends it.
    fn agent_send_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.agent_card.as_mut() else { return };
        let CardState::Choose(request) = &card.state else { return };
        match card.routes.len() {
            0 => card.state = CardState::Failed(Failure::NotInstalled),
            1 => {
                let (route, request) = (card.routes[0].clone(), request.clone());
                self.agent_send(route, request, window, cx);
            }
            _ => {}
        }
    }

    /// "Fix with Agent" on the problem starting at `offset` of the active editor.
    pub(super) fn fix_with_agent(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !crate::policy::current().editor_agent_actions() {
            return self.alert(tr("policy.off"), String::new(), false);
        }
        let Some(editor) = self.active_editor() else { return };
        let Some((problem, line)) = crate::lsp::problem_text(editor.entity_id(), offset, cx) else {
            return;
        };
        let text = editor.read(cx).value().to_string();
        let region = ea::region(
            &text,
            line.saturating_sub(ea::CONTEXT_LINES),
            line + ea::CONTEXT_LINES,
        );
        self.open_agent_card(Some(Request::Fix { problem, line }), region, window, cx);
    }

    /// "Ask Agent" on the selection (or the cursor line) of the active editor.
    pub(super) fn ask_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !crate::policy::current().editor_agent_actions() {
            return self.alert(tr("policy.off"), String::new(), false);
        }
        let Some(editor) = self.active_editor() else { return };
        let state = editor.read(cx);
        let range = state.selected_range();
        let text = state.value().to_string();
        let line_of = |offset: usize| text[..offset.min(text.len())].matches('\n').count() + 1;
        let (first, mut last) = (line_of(range.start), line_of(range.end));
        // A selection that ends at the start of a line does not take that line.
        if range.end > range.start && text[..range.end.min(text.len())].ends_with('\n') {
            last = last.saturating_sub(1).max(first);
        }
        let region = ea::region(&text, first, last);
        self.open_agent_card(None, region, window, cx);
    }

    pub(super) fn agent_question_sent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let question = self.agent_input.read(cx).value().trim().to_owned();
        let Some(card) = self.agent_card.as_mut() else { return };
        if question.is_empty() || !matches!(card.state, CardState::Question) {
            return;
        }
        card.state = CardState::Choose(Request::Ask { question });
        self.agent_send_first(window, cx);
        cx.notify();
    }

    fn agent_send(&mut self, route: Route, request: Request, _: &mut Window, cx: &mut Context<Self>) {
        if let Route::Session { tab, .. } = route
            && self.user_first(tab, cx)
        {
            return;
        }
        let Some(card) = self.agent_card.as_mut() else { return };
        let one_shot = matches!(route, Route::OneShot(_));
        let prompt = ea::prompt(&request, &card.file, &card.region, one_shot);
        // Code and questions stay out of the log; only what was asked of which agent, where.
        let (agent, kind) = match &route {
            Route::Session { agent, .. } => (*agent, "session"),
            Route::OneShot(agent) => (*agent, "one-shot"),
        };
        crate::audit::event(
            self.workspaces.get(self.active_workspace).map(|ws| ws.root.as_path()),
            "editor.agent",
            serde_json::json!({
                "action": if matches!(request, Request::Fix { .. }) { "fix" } else { "ask" },
                "agent": format!("{agent:?}").to_lowercase(),
                "route": kind,
                "file": card.file.display().to_string(),
                "lines": [card.region.first, card.region.last],
            }),
        );
        match route {
            Route::Session { tab, agent } => {
                card.state = CardState::Sent { agent, tab };
                self.type_into_session(tab, prompt, cx);
            }
            Route::OneShot(agent) => {
                card.state = CardState::Running(agent);
                let cwd = self
                    .workspaces
                    .get(self.active_workspace)
                    .map_or_else(|| card.file.clone(), |ws| ws.root.clone());
                let region = card.region.clone();
                let tab = card.tab;
                let timeout = std::time::Duration::from_secs(self.settings.editor_agent_timeout);
                cx.spawn(async move |this, cx| {
                    let result = cx
                        .background_spawn(
                            async move { ea::run_one_shot(agent, &prompt, &cwd, timeout) },
                        )
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(card) = this.agent_card.as_mut().filter(|c| c.tab == tab) {
                            card.state = match result {
                                Ok(out) => CardState::Answer(ea::parse_reply(&out, &region)),
                                Err(failure) => CardState::Failed(failure),
                            };
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }

    fn agent_apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.agent_card.as_ref() else { return };
        let CardState::Answer(Reply { replace: Some(new), .. }) = &card.state else { return };
        let Some(editor) = self.tab_ref(card.tab).and_then(|t| t.editor.clone()) else { return };
        let (region, new) = (card.region.clone(), new.clone());
        let text = editor.read(cx).value().to_string();
        let Some(_) = ea::apply(&text, &region, &new) else {
            if let Some(card) = self.agent_card.as_mut() {
                card.state = CardState::Failed(Failure::Other(tr("editor.agent.changed").into()));
            }
            cx.notify();
            return;
        };
        // Replace just the region's bytes, as one undo step.
        let start: usize = text.split('\n').take(region.first - 1).map(|l| l.len() + 1).sum();
        let end = start + region.text.len();
        editor.update(cx, |state, cx| {
            state.set_selected_range(start..end, cx);
            state.replace(new.clone(), window, cx);
        });
        self.agent_card = None;
        cx.notify();
    }

    /// The card over the bottom of the editor of tab `tab`, when it has one.
    pub(super) fn render_agent_card(&self, tab: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let card = self.agent_card.as_ref().filter(|c| c.tab == tab)?;
        let close = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.agent_card = None;
            cx.notify();
        });
        let button = |id: &'static str, label: String, primary: bool| {
            div()
                .id(id)
                .flex_shrink_0()
                .px(px(10.))
                .h(px(theme::CONTROL_H))
                .flex()
                .items_center()
                .rounded(px(theme::RADIUS_CONTROL))
                .text_size(px(theme::TEXT_SMALL))
                .cursor_pointer()
                .when(primary, |b| b.bg(theme::accent()).text_color(gpui_kit::white()))
                .when(!primary, |b| b.bg(theme::control()).hover(|b| b.bg(theme::control_hover())))
                .child(label)
        };
        let lines = if card.region.first == card.region.last {
            tr_args("editor.agent.line", &[("n", &card.region.first)])
        } else {
            tr_args(
                "editor.agent.lines",
                &[("from", &card.region.first), ("to", &card.region.last)],
            )
        };
        let mut body = div().flex().flex_col().gap(px(8.));
        let mut actions = div().flex().items_center().gap(px(8.));
        match &card.state {
            CardState::Question => {
                body = body.child(Input::new(&self.agent_input));
                actions = actions.child(
                    button("agent-send", tr("editor.agent.send").into(), true).on_click(
                        cx.listener(|this, _, window, cx| this.agent_question_sent(window, cx)),
                    ),
                );
            }
            CardState::Choose(request) => {
                body = body.child(muted(tr("editor.agent.choose")));
                for (ix, route) in card.routes.iter().enumerate() {
                    let label = match route {
                        Route::Session { tab, agent } => tr_args(
                            "editor.agent.to_session",
                            &[("agent", &agent.label()), ("tab", &self.tab_title_of(*tab, cx))],
                        ),
                        Route::OneShot(agent) => {
                            tr_args("editor.agent.one_shot", &[("agent", &agent.label())])
                        }
                    };
                    let (route, request) = (route.clone(), request.clone());
                    actions = actions.child(
                        button(choose_id(ix), label, ix == 0).on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.agent_send(route.clone(), request.clone(), window, cx)
                            },
                        )),
                    );
                }
            }
            CardState::Running(agent) => {
                body = body.child(muted(tr_args("editor.agent.running", &[("agent", &agent.label())])));
            }
            CardState::Sent { agent, tab } => {
                body = body.child(muted(tr_args(
                    "editor.agent.sent",
                    &[("agent", &agent.label()), ("tab", &self.tab_title_of(*tab, cx))],
                )));
                let tab = *tab;
                actions = actions.child(button("agent-show", tr("editor.agent.show").into(), true).on_click(
                    cx.listener(move |this, _, window, cx| {
                        if let Some((w, t)) = this.find_tab(tab) {
                            this.select_tab(w, t);
                            this.focus_active(window, cx);
                        }
                        cx.notify();
                    }),
                ));
            }
            CardState::Answer(reply) => {
                if !reply.text.is_empty() {
                    body = body.child(
                        div()
                            .text_size(px(theme::TEXT))
                            .text_color(theme::text())
                            .child(TextView::markdown("agent-answer", reply.text.clone()).selectable(true)),
                    );
                }
                if let Some(new) = &reply.replace {
                    body = body.child(diff_view(&card.region.text, new));
                    actions = actions
                        .child(button("agent-apply", tr("editor.agent.apply").into(), true).on_click(
                            cx.listener(|this, _, window, cx| this.agent_apply(window, cx)),
                        ))
                        .child(button("agent-discard", tr("editor.agent.discard").into(), false).on_click(close));
                }
            }
            CardState::Failed(failure) => {
                let (message, detail) = failure_text(failure);
                body = body
                    .child(div().text_size(px(theme::TEXT)).text_color(theme::deleted()).child(message))
                    .children(detail.map(|d| {
                        div()
                            .text_size(px(theme::TEXT_CAPTION))
                            .text_color(theme::text_muted())
                            .font_family(theme::mono_font())
                            .child(d)
                    }));
            }
        }
        let close_button = div()
            .id("agent-close")
            .px(px(6.))
            .rounded(px(theme::RADIUS_CONTROL))
            .cursor_pointer()
            .text_color(theme::text_muted())
            .hover(|d| d.bg(theme::control_hover()))
            .child("✕")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.agent_card = None;
                cx.notify();
            }));
        Some(
            div()
                .absolute()
                .left(px(16.))
                .right(px(16.))
                .bottom(px(40.))
                .child(
                    div()
                        .id("agent-card")
                        .occlude()
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .p(px(12.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .rounded(px(theme::RADIUS_MENU))
                        .bg(theme::popover())
                        .border_1()
                        .border_color(theme::border())
                        .shadow_lg()
                        .font_family(theme::UI_FONT)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_size(px(theme::TEXT_SMALL))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(match &card.state {
                                            CardState::Question => tr("editor.agent.ask_title"),
                                            _ => tr("editor.agent.title"),
                                        }),
                                )
                                .child(div().flex_1().text_color(theme::text_muted()).child(lines))
                                .child(close_button),
                        )
                        .child(body)
                        .child(actions),
                )
                .into_any_element(),
        )
    }

    fn tab_title_of(&self, id: usize, cx: &App) -> String {
        self.tab_ref(id).map(|t| tab_label(t, cx).to_string()).unwrap_or_default()
    }

    pub(super) fn tab_ref(&self, id: usize) -> Option<&crate::workspace::Tab> {
        let (w, t) = self.find_tab(id)?;
        self.workspaces.get(w)?.tabs.get(t)
    }
}

fn choose_id(ix: usize) -> &'static str {
    ["agent-route-0", "agent-route-1", "agent-route-2", "agent-route-3", "agent-route-4"][ix.min(4)]
}

fn muted(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(theme::TEXT_SMALL))
        .text_color(theme::text_secondary())
        .child(text.into())
}

/// (message, details) for a failed run.
pub(super) fn failure_text(failure: &Failure) -> (String, Option<String>) {
    match failure {
        Failure::NotInstalled => (tr("editor.agent.not_installed").into(), None),
        Failure::SignedOut => (tr("editor.agent.signed_out").into(), None),
        Failure::Limit => (tr("editor.agent.limit").into(), None),
        Failure::TimedOut => (tr("editor.agent.timed_out").into(), None),
        Failure::Other(detail) => (
            tr("editor.agent.failed").into(),
            Some(detail.clone()).filter(|d| !d.is_empty()),
        ),
    }
}

/// Removed lines red, added lines green, in the code font.
fn diff_view(old: &str, new: &str) -> Div {
    let rows = ea::fold(ea::diff(old, new), 2).into_iter().map(|line| {
        let Some(line) = line else {
            return div().px(px(26.)).text_color(theme::text_muted()).child("⋯");
        };
        let (mark, text, bg, fg) = match line {
            DiffLine::Same(t) => (" ", t, None, theme::text_secondary()),
            DiffLine::Removed(t) => ("−", t, Some(rgba(0xFF8A8022)), theme::deleted()),
            DiffLine::Added(t) => ("+", t, Some(rgba(0x7EE08F22)), theme::added()),
        };
        div()
            .flex()
            .gap(px(8.))
            .px(px(8.))
            .when_some(bg, |d, bg| d.bg(bg))
            .child(div().w(px(10.)).text_color(fg).child(mark))
            .child(div().text_color(theme::text()).whitespace_nowrap().child(text))
    });
    div()
        .rounded(px(theme::RADIUS_CONTROL))
        .border_1()
        .border_color(theme::border())
        .py(px(4.))
        .font_family(theme::mono_font())
        .text_size(px(theme::TEXT_SMALL))
        .flex()
        .flex_col()
        .children(rows)
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;

    use super::super::test_ui::{self, AppWindow, typed, wait_until};
    use super::{AgentCard, CardState};
    use crate::editor_agent::{self as ea, Failure, Reply, Request, Route};
    use crate::i18n::tr;
    use crate::sessions::Agent;

    /// A repository with `a.txt`, its first tab running a (fake) Claude Code session and an editor
    /// tab on `a.txt` in view. Returns the window and the session tab.
    fn open(cx: &mut TestAppContext, repo: &test_ui::Repo) -> (AppWindow, usize) {
        repo.commit("a.txt", "one\ntwo\nthree\n", "first");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let session = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        app.started(cx, session);
        test_ui::shell_runs(session, Some((std::process::id(), "claude")));
        wait_until(cx, app.window, |cx| {
            app.read(cx, |a, cx| !a.agent_sessions(0, cx).is_empty())
        });
        let file = repo.work.join("a.txt");
        let opened = app.command(cx, None, &["open", file.to_str().expect("utf-8 temp path")]);
        let id = opened.expect("opened")["id"].as_u64().expect("an id") as usize;
        app.act(cx, move |a, window, cx| {
            let (w, t) = a.find_tab(id).expect("the editor tab");
            a.select_tab(w, t);
            a.focus_active(window, cx);
        });
        (app, session)
    }

    fn state(app: &AppWindow, cx: &mut TestAppContext) -> Option<&'static str> {
        app.read(cx, |a, _| {
            a.agent_card.as_ref().map(|c| match c.state {
                CardState::Question => "question",
                CardState::Choose(_) => "choose",
                CardState::Running(_) => "running",
                CardState::Sent { .. } => "sent",
                CardState::Answer(_) => "answer",
                CardState::Failed(_) => "failed",
            })
        })
    }

    #[gpui_kit::test]
    fn the_session_in_the_workspace_is_found(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("eagent-sessions");
        let (app, session) = open(cx, &repo);
        let found = app.read(cx, |a, cx| a.agent_sessions(0, cx));
        assert!(found == [(session, Agent::Claude)], "{found:?}");
    }

    #[gpui_kit::test]
    fn ask_agent_types_the_question_into_the_session(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("eagent-ask");
        let (app, session) = open(cx, &repo);
        app.act(cx, |a, window, cx| a.ask_agent(window, cx));
        assert_eq!(state(&app, cx), Some("question"));
        app.act(cx, move |a, window, cx| {
            // Only the session, whatever is installed here: a one-shot run would start a program.
            if let Some(card) = a.agent_card.as_mut() {
                card.routes = vec![Route::Session { tab: session, agent: Agent::Claude }];
            }
            a.agent_input.update(cx, |s, cx| s.set_value("why is it slow?", window, cx));
            a.agent_question_sent(window, cx);
        });
        assert_eq!(state(&app, cx), Some("sent"));
        wait_until(cx, app.window, |_| typed(session).contains("why is it slow?"));
    }

    #[gpui_kit::test]
    fn an_empty_question_sends_nothing(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("eagent-empty");
        let (app, _) = open(cx, &repo);
        app.act(cx, |a, window, cx| {
            a.ask_agent(window, cx);
            a.agent_input.update(cx, |s, cx| s.set_value("   ", window, cx));
            a.agent_question_sent(window, cx);
        });
        assert_eq!(state(&app, cx), Some("question"));
    }

    #[gpui_kit::test]
    fn nowhere_to_send_says_the_agent_is_not_installed(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("eagent-none");
        let (app, _) = open(cx, &repo);
        app.act(cx, |a, window, cx| {
            let tab = a.active_tab_id().expect("the editor tab");
            let file = repo_file(a, tab);
            a.agent_card = Some(AgentCard {
                tab,
                file,
                region: ea::region("one\n", 1, 1),
                routes: Vec::new(),
                state: CardState::Choose(Request::Ask { question: "q".into() }),
            });
            a.agent_send_first(window, cx);
        });
        let failed = app.read(cx, |a, _| {
            matches!(a.agent_card.as_ref().map(|c| &c.state), Some(CardState::Failed(Failure::NotInstalled)))
        });
        assert!(failed);
    }

    fn repo_file(a: &super::CozzleApp, tab: usize) -> std::path::PathBuf {
        a.tab_ref(tab).and_then(|t| t.file.clone()).expect("an editor tab has a file")
    }

    #[gpui_kit::test]
    fn apply_replaces_only_the_region(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("eagent-apply");
        let (app, _) = open(cx, &repo);
        app.act(cx, |a, window, cx| {
            let tab = a.active_tab_id().expect("the editor tab");
            let file = repo_file(a, tab);
            a.agent_card = Some(AgentCard {
                tab,
                file,
                region: ea::region("one\ntwo\nthree\n", 2, 2),
                routes: Vec::new(),
                state: CardState::Answer(Reply { text: "done".into(), replace: Some("TWO".into()) }),
            });
            a.agent_apply(window, cx);
        });
        let text = app.read(cx, |a, cx| a.active_editor().map(|e| e.read(cx).value().to_string()));
        assert_eq!(text.as_deref(), Some("one\nTWO\nthree\n"));
        assert!(app.read(cx, |a, _| a.agent_card.is_none()), "applying closes the card");
    }

    #[gpui_kit::test]
    fn apply_refuses_a_region_that_changed(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("eagent-stale");
        let (app, _) = open(cx, &repo);
        app.act(cx, |a, window, cx| {
            let tab = a.active_tab_id().expect("the editor tab");
            let file = repo_file(a, tab);
            a.agent_card = Some(AgentCard {
                tab,
                file,
                region: ea::region("one\nTWENTY\nthree\n", 2, 2),
                routes: Vec::new(),
                state: CardState::Answer(Reply { text: String::new(), replace: Some("x".into()) }),
            });
            a.agent_apply(window, cx);
        });
        assert_eq!(state(&app, cx), Some("failed"));
        let text = app.read(cx, |a, cx| a.active_editor().map(|e| e.read(cx).value().to_string()));
        assert_eq!(text.as_deref(), Some("one\ntwo\nthree\n"));
    }

    #[gpui_kit::test]
    fn diff_comments_go_to_the_session_and_show_it(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("eagent-comments");
        let (app, session) = open(cx, &repo);
        let file = repo.work.join("a.txt");
        let sent = app.act(cx, move |a, window, cx| {
            let comment = ea::LineComment {
                first: 2,
                last: 2,
                lines: "2".into(),
                quote: "+two".into(),
                text: "rename this".into(),
            };
            a.send_diff_comments(&file, &[comment], window, cx)
        });
        assert!(sent);
        assert_eq!(app.read(cx, |a, _| a.active_tab_id()), Some(session));
        wait_until(cx, app.window, |_| typed(session).contains("rename this"));
    }

    #[gpui_kit::test]
    fn diff_comments_without_an_agent_say_so(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("eagent-no-agent");
        repo.commit("a.txt", "one\n", "first");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let file = repo.work.join("a.txt");
        let sent = app.act(cx, move |a, window, cx| a.send_diff_comments(&file, &[], window, cx));
        assert!(!sent);
        assert_eq!(app.read(cx, |a, _| a.alerts[0].title.clone()), tr("app.git.no_agent"));
    }

    #[gpui_kit::test]
    fn a_design_note_goes_to_the_session(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("eagent-design");
        let (app, session) = open(cx, &repo);
        let opener = app.read(cx, |a, _| a.active_tab_id().expect("a tab"));
        app.act(cx, move |a, _, cx| {
            a.design_note(opener, &crate::browser::Design::Send("make it blue".into()), cx)
        });
        wait_until(cx, app.window, |_| typed(session).contains("make it blue"));
        app.act(cx, move |a, _, cx| a.design_note(opener, &crate::browser::Design::Blocked, cx));
        assert_eq!(app.read(cx, |a, _| a.alerts[0].title.clone()), tr("browser.design.filled"));
    }
}
