//! 사이드바 탭 아래 서브에이전트 목록과 서브에이전트 진행 보기 탭.
//!
//! 기록 파일만 읽는다. 보기 탭을 닫아도 서브에이전트는 그대로 돈다.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use super::*;
use crate::i18n::{tr, tr_args};
use crate::subagents::{self, Entry, State, Subagent};

/// 목록과 진행을 다시 읽는 간격.
const POLL: Duration = Duration::from_secs(3);
pub(super) const SUB_ROW_HEIGHT: f32 = 22.;

/// 탭 id와 그 탭에서 새로 읽은 (세션 기록, 서브에이전트들).
type Lists = Vec<(usize, Option<(PathBuf, Vec<Subagent>)>)>;

#[derive(Default)]
pub(super) struct Subagents {
    /// 탭 id → (그 탭 Claude Code의 세션 기록, 서브에이전트들).
    /// 에이전트가 끝난 뒤에도 마지막 세션의 목록을 남긴다.
    lists: HashMap<usize, (PathBuf, Vec<Subagent>)>,
    /// 목록을 접은 탭.
    folded: HashSet<usize>,
    /// 보기 탭 id → (진행, 그 탭의 스크롤).
    logs: HashMap<usize, (Vec<Entry>, ScrollHandle)>,
}

impl CozzleApp {
    /// 서브에이전트 목록과 보고 있는 진행 탭을 몇 초마다 다시 읽는다.
    pub(super) fn watch_subagents(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok((targets, viewers)) = this.update(cx, |this, cx| this.subagent_targets(cx))
                else {
                    break;
                };
                let (lists, logs) = cx
                    .background_spawn(async move {
                        let lists: Lists = targets
                            .into_iter()
                            .map(|(tab, process, known)| {
                                let session = process
                                    .and_then(|(pid, cwd)| subagents::session_file(pid, &cwd))
                                    .or(known);
                                let list = session.map(|s| {
                                    let agents = subagents::list(&s);
                                    (s, agents)
                                });
                                (tab, list)
                            })
                            .collect();
                        let logs: Vec<(usize, Vec<Entry>)> = viewers
                            .into_iter()
                            .map(|(tab, path)| (tab, subagents::log(&path)))
                            .collect();
                        (lists, logs)
                    })
                    .await;
                let alive = this
                    .update(cx, |this, cx| this.apply_subagents(lists, logs, cx))
                    .is_ok();
                if !alive {
                    break;
                }
                cx.background_executor().timer(POLL).await;
            }
        })
        .detach();
    }

    /// 읽을 대상: 각 터미널 탭의 (탭 id, Claude Code 프로세스와 작업 폴더, 지난번 세션 기록),
    /// 그리고 화면에 보이는 진행 탭들.
    #[allow(clippy::type_complexity)]
    fn subagent_targets(
        &self,
        cx: &App,
    ) -> (
        Vec<(usize, Option<(u32, PathBuf)>, Option<PathBuf>)>,
        Vec<(usize, PathBuf)>,
    ) {
        let mut targets = Vec::new();
        for tab in self.workspaces.iter().flat_map(|ws| &ws.tabs) {
            let Some(terminal) = &tab.terminal else {
                continue;
            };
            let process = (Self::terminal_agent(terminal, cx) == Some(Agent::Claude))
                .then(|| {
                    let state = terminal.read(cx);
                    let pid = state.foreground()?.pid();
                    let cwd = state
                        .cwd()
                        .map_or_else(|| tab.cwd.clone(), Path::to_path_buf);
                    Some((pid, cwd))
                })
                .flatten();
            let known = self.sub.lists.get(&tab.id).map(|(s, _)| s.clone());
            if process.is_some() || known.is_some() {
                targets.push((tab.id, process, known));
            }
        }
        (targets, self.shown_viewers())
    }

    /// 화면에 보이는 진행 탭(보는 칸과 나눈 옆 칸)과 그 기록 파일.
    fn shown_viewers(&self) -> Vec<(usize, PathBuf)> {
        self.workspaces
            .iter()
            .enumerate()
            .flat_map(|(w, ws)| ws.tabs.iter().enumerate().map(move |(t, tab)| (w, t, tab)))
            .filter(|(w, t, tab)| tab.kind == TabKind::Subagent && self.is_shown(*w, *t))
            .filter_map(|(_, _, tab)| Some((tab.id, tab.file.clone()?)))
            .collect()
    }

    fn apply_subagents(
        &mut self,
        lists: Lists,
        logs: Vec<(usize, Vec<Entry>)>,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        for (tab, list) in lists {
            let list = list.filter(|(_, agents)| !agents.is_empty());
            if self.sub.lists.get(&tab) != list.as_ref() {
                changed = true;
                match list {
                    Some(list) => self.sub.lists.insert(tab, list),
                    None => self.sub.lists.remove(&tab),
                };
            }
        }
        for (tab, entries) in logs {
            changed |= self.set_log(tab, entries);
        }
        // 닫힌 탭의 것은 버린다.
        let open: HashSet<usize> = self
            .workspaces
            .iter()
            .flat_map(|ws| ws.tabs.iter().map(|t| t.id))
            .collect();
        self.sub.lists.retain(|tab, _| open.contains(tab));
        self.sub.logs.retain(|tab, _| open.contains(tab));
        self.sub.folded.retain(|tab| open.contains(tab));
        if changed {
            cx.notify();
        }
    }

    /// 진행을 바꾸고, 늘었으면 맨 아래로 내린다.
    fn set_log(&mut self, tab: usize, entries: Vec<Entry>) -> bool {
        let Some((old, scroll)) = self.sub.logs.get_mut(&tab) else {
            let scroll = ScrollHandle::new();
            scroll.scroll_to_bottom();
            self.sub.logs.insert(tab, (entries, scroll));
            return true;
        };
        if *old == entries {
            return false;
        }
        if old.len() != entries.len() {
            scroll.scroll_to_bottom();
        }
        *old = entries;
        true
    }

    /// 진행 탭이 처음 보이면 바로 읽는다. 그 뒤로는 `watch_subagents`가 읽는다.
    pub(super) fn ensure_subagent_log(&mut self) {
        for (id, path) in self.shown_viewers() {
            if !self.sub.logs.contains_key(&id) {
                self.set_log(id, subagents::log(&path));
            }
        }
    }

    /// `cozzle agents [탭]`: 그 탭 Claude Code의 서브에이전트. 기다리지 않고 지금 기록을 읽는다.
    pub(super) fn subagents_json(&self, w: usize, t: usize, cx: &App) -> serde_json::Value {
        let tab = &self.workspaces[w].tabs[t];
        let process = tab
            .terminal
            .as_ref()
            .filter(|terminal| Self::terminal_agent(terminal, cx) == Some(Agent::Claude))
            .and_then(|terminal| {
                let state = terminal.read(cx);
                let cwd = state
                    .cwd()
                    .map_or_else(|| tab.cwd.clone(), Path::to_path_buf);
                subagents::session_file(state.foreground()?.pid(), &cwd)
            });
        let agents = process
            .or_else(|| self.sub.lists.get(&tab.id).map(|(s, _)| s.clone()))
            .map(|session| subagents::list(&session))
            .unwrap_or_default();
        serde_json::Value::Array(
            agents
                .iter()
                .map(|a| {
                    serde_json::json!({
                        "id": a.id,
                        "name": a.name,
                        "kind": a.kind,
                        "state": a.state.label(),
                        "elapsed": subagents::elapsed_label(a.elapsed),
                    })
                })
                .collect(),
        )
    }

    /// 서브에이전트 진행 탭을 연다. 이미 열려 있으면 그 탭으로 간다.
    fn open_subagent(
        &mut self,
        workspace: usize,
        agent: &Subagent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.workspaces.iter().enumerate().find_map(|(w, ws)| {
            ws.tabs
                .iter()
                .position(|t| t.kind == TabKind::Subagent && t.file.as_ref() == Some(&agent.path))
                .map(|t| (w, t))
        });
        let (w, t) = open.unwrap_or_else(|| {
            let ws = &mut self.workspaces[workspace];
            let mut tab = crate::workspace::Tab::new(TabKind::Subagent, ws.root.clone());
            tab.title = Some(agent.name.clone());
            tab.file = Some(agent.path.clone());
            ws.tabs.push(tab);
            ws.open = true;
            (workspace, ws.tabs.len() - 1)
        });
        self.select_tab(w, t);
        self.focus_active(window, cx);
    }

    /// 사이드바 탭 행 아래의 서브에이전트 목록. 접으면 머리 줄만 남는다.
    pub(super) fn subagent_rows(
        &self,
        workspace: usize,
        tab_id: usize,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let Some((_, all)) = self.sub.lists.get(&tab_id) else {
            return Vec::new();
        };
        let viewing = self
            .workspaces
            .get(self.active_workspace)
            .and_then(|ws| ws.tabs.get(self.active_tab))
            .filter(|t| t.kind == TabKind::Subagent)
            .and_then(|t| t.file.clone());
        // 끝난 서브에이전트는 사이드바에서 뺀다. 지금 진행 탭으로 보고 있는 것만 남긴다.
        let agents: Vec<&Subagent> = all
            .iter()
            .filter(|a| a.state == State::Running || viewing.as_ref() == Some(&a.path))
            .collect();
        if agents.is_empty() {
            return Vec::new();
        }
        let folded = self.sub.folded.contains(&tab_id);
        let running = agents.iter().filter(|a| a.state == State::Running).count();
        let header = div()
            .id(("subagents", tab_id))
            .h(px(SUB_ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(5.))
            .pl(px(38.))
            .pr(px(6.))
            .rounded(px(6.))
            .text_size(px(11.))
            .text_color(theme::text_muted())
            .relative()
            .child(crate::motion::hover_fill(rgba(0xFFFFFF0F), 6.))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.sub.folded.remove(&tab_id) {
                    this.sub.folded.insert(tab_id);
                }
                cx.notify();
            }))
            .child(icon(
                if folded {
                    "chevron-right"
                } else {
                    "chevron-down"
                },
                10.,
                theme::text_muted(),
            ))
            .child(
                div()
                    .flex_1()
                    .child(tr_args("agent.subagent.header", &[("n", &agents.len())])),
            )
            .when(running > 0, |row| {
                row.child(
                    div()
                        .text_color(theme::accent())
                        .child(tr_args("agent.subagent.running_count", &[("n", &running)])),
                )
            });
        let mut rows = vec![header.into_any_element()];
        if folded {
            return rows;
        }
        for agent in agents {
            let current = viewing.as_ref() == Some(&agent.path);
            let mark = match agent.state {
                State::Done => icon("check", 11., theme::added()).into_any_element(),
                State::Running => div()
                    .size(px(7.))
                    .mx(px(2.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(theme::accent())
                    .into_any_element(),
                State::Stopped => div()
                    .size(px(7.))
                    .mx(px(2.))
                    .flex_shrink_0()
                    .rounded_full()
                    .border_1()
                    .border_color(theme::text_muted())
                    .into_any_element(),
            };
            let clicked = agent.clone();
            // 새로 생긴 줄은 살짝 내려오며 떠오른다.
            let appear = SharedString::from(format!("subagent-in-{tab_id}-{}", agent.id));
            rows.push(
                crate::motion::drop_in(
                    div()
                        .id(SharedString::from(format!(
                            "subagent-{tab_id}-{}",
                            agent.id
                        )))
                        .h(px(SUB_ROW_HEIGHT))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .pl(px(40.))
                        .pr(px(6.))
                        .rounded(px(6.))
                        .text_size(px(12.))
                        .when(current, |row| row.bg(theme::selection()))
                        .relative()
                        .when(!current, |row| {
                            row.child(crate::motion::hover_fill(rgba(0xFFFFFF0F), 6.))
                        })
                        .tooltip({
                            let tip = format!(
                                "{} · {} · {}",
                                agent.kind,
                                agent.state.title(),
                                subagents::elapsed_text(agent.elapsed)
                            );
                            move |_, cx| cx.new(|_| Tip(tip.clone().into())).into()
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_subagent(workspace, &clicked, window, cx);
                            cx.notify();
                        }))
                        .child(mark)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_color(if agent.state == State::Running {
                                    theme::text()
                                } else {
                                    theme::text_secondary()
                                })
                                .child(agent.name.clone()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(11.))
                                .text_color(theme::text_muted())
                                .child(subagents::elapsed_text(agent.elapsed)),
                        ),
                    appear,
                )
                .into_any_element(),
            );
        }
        rows
    }

    /// 서브에이전트 진행 보기 탭 본문.
    pub(super) fn render_subagent(
        &self,
        tab: &crate::workspace::Tab,
        _cx: &Context<Self>,
    ) -> AnyElement {
        let agent = tab.file.as_ref().and_then(|path| {
            self.sub
                .lists
                .values()
                .flat_map(|(_, agents)| agents)
                .find(|a| &a.path == path)
        });
        let title = agent
            .map(|a| a.name.clone())
            .or_else(|| tab.title.clone())
            .unwrap_or_default();
        let detail = agent.map(|a| {
            format!(
                "{} · {} · {}",
                a.kind,
                a.state.title(),
                subagents::elapsed_text(a.elapsed)
            )
        });
        let log = self.sub.logs.get(&tab.id);
        let entries = log.map(|(entries, _)| entries);
        let body = match entries {
            None => vec![muted(tr("agent.subagent.log_loading").into()).into_any_element()],
            Some(entries) if entries.is_empty() => {
                vec![muted(tr("agent.subagent.log_empty").into()).into_any_element()]
            }
            Some(entries) => entries.iter().map(entry_view).collect(),
        };
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(20.))
                    .py(px(12.))
                    .border_b_1()
                    .border_color(theme::border())
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme::text_muted())
                            .child(detail.unwrap_or_else(|| tr("agent.subagent.read_only").into())),
                    ),
            )
            .child(
                div()
                    .id(("subagent-log", tab.id))
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .when_some(log, |list, (_, scroll)| list.track_scroll(scroll))
                    .px(px(20.))
                    .py(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .children(body),
            )
            .into_any_element()
    }
}

fn muted(text: String) -> Div {
    div().text_color(theme::text_muted()).child(text)
}

fn entry_view(entry: &Entry) -> AnyElement {
    match entry {
        Entry::Prompt(text) => div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(10.))
            .rounded(px(8.))
            .bg(rgba(0xFFFFFF0A))
            .child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::text_muted())
                    .child(tr("agent.subagent.prompt")),
            )
            .child(
                div()
                    .text_color(theme::text_secondary())
                    .child(text.clone()),
            )
            .into_any_element(),
        Entry::Text(text) => div().child(text.clone()).into_any_element(),
        Entry::Tool { name, summary } => div()
            .flex()
            .items_center()
            .gap(px(6.))
            .min_w(px(0.))
            .child(icon("wrench", 12., theme::claude()))
            .child(
                div()
                    .flex_shrink_0()
                    .font_family(theme::mono_font())
                    .text_size(px(12.))
                    .child(name.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .child(summary.clone()),
            )
            .into_any_element(),
        Entry::Result { summary, failed } => div()
            .pl(px(18.))
            .min_w(px(0.))
            .truncate()
            .font_family(theme::mono_font())
            .text_size(px(11.))
            .text_color(if *failed {
                theme::deleted()
            } else {
                theme::text_muted()
            })
            .child(if summary.is_empty() {
                tr("agent.subagent.empty_result").to_owned()
            } else {
                format!("↳ {summary}")
            })
            .into_any_element(),
    }
}
