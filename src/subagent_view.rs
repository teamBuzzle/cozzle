//! 사이드바 탭 아래 서브에이전트 목록과 서브에이전트 진행 보기 탭.
//!
//! - 서브에이전트(Claude Code의 Agent·Task 도구, Codex의 하위 에이전트)는 에이전트 프로세스 안에서 돌아 터미널이 없다.
//!   진행 보기는 기록 파일을 터미널처럼 그린다: 고정폭 글꼴, 터미널 색, 새 줄을 따라 내려가기.
//! - A click opens a running one of Claude Code in its agent's terminal instead (`subagent_panel`).
//! - tmux 창에서 도는 팀원은 진짜 터미널이 있다. 누르면 그 창에 `tmux attach`로 붙는 터미널 탭을 연다.
//!
//! 기록 파일만 읽는다. 보기 탭을 닫아도 서브에이전트는 그대로 돈다.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime};

use gpui_kit::base::{SelectableText, TextSelectionHandle};

use super::*;
use crate::i18n::{tr, tr_args};
use crate::agent_state::Task;
use crate::subagents::{self, Entry, Pane, State, Subagent};

/// 보이는 진행 탭을 다시 읽는 간격. 기록이 바뀌었을 때만 다시 푼다.
const LIVE: Duration = Duration::from_millis(400);
/// 목록은 `LIVE` 몇 번에 한 번(약 3초) 다시 읽는다.
const LIST_EVERY: u32 = 8;
/// 서브에이전트가 띄운 것을 한 단계마다 들여 쓰는 폭.
const SUB_INDENT: f32 = 12.;
/// 들여 쓰기는 이 단계까지만. 사이드바가 좁다.
const SUB_INDENT_MAX: usize = 3;
/// 맨 아래에서 이만큼 안이면 따라 내려가는 중으로 본다.
const FOLLOW_SLACK: f32 = 8.;
/// 끝난 서브에이전트가 사이드바에 남는 시간. 기록 탭을 열어 두면 그 뒤에도 남는다.
const RECENT: Duration = Duration::from_secs(5 * 60);
pub(super) const SUB_ROW_HEIGHT: f32 = 22.;

/// 탭 id, 그 탭에서 새로 읽은 (세션 기록, 서브에이전트들), 그 탭 에이전트 프로세스가 시작한 시각.
type Lists = Vec<(usize, Option<(PathBuf, Vec<Subagent>)>, Option<SystemTime>)>;
/// 보기 탭 id, 다시 읽은 서브에이전트, 기록 파일 표시, 바뀌었으면 새 진행.
type Reads = Vec<(usize, Option<Subagent>, Stamp, Option<Vec<Entry>>)>;
/// 기록 파일의 크기와 고친 시각. 같으면 다시 풀지 않는다.
type Stamp = Option<(u64, SystemTime)>;

#[derive(Default)]
pub(super) struct Subagents {
    /// 탭 id → (그 탭 Claude Code의 세션 기록, 서브에이전트들).
    /// 에이전트가 끝난 뒤에도 마지막 세션의 목록을 남긴다.
    pub(super) lists: HashMap<usize, (PathBuf, Vec<Subagent>)>,
    /// 탭 id → 그 탭 Claude Code 프로세스가 시작한 시각. 서브에이전트가 아직 도는지 가린다.
    leaders: HashMap<usize, SystemTime>,
    /// 목록을 접은 탭.
    folded: HashSet<usize>,
    /// 보기 탭 id → 진행.
    logs: HashMap<usize, Log>,
    /// Tabs where a subagent is being opened in the terminal (`subagent_panel`).
    pub(super) opening: HashMap<usize, super::subagent_panel::Opening>,
}

impl Subagents {
    /// Drops the last list of a tab whose agent is gone once the session runs in another tab, as after `/background`
    /// and `claude attach`: its subagents would be listed twice. Whether there was one.
    fn drop_moved(&mut self) -> bool {
        let before = self.lists.len();
        let runs: HashSet<PathBuf> =
            self.lists.iter().filter(|(tab, _)| self.leaders.contains_key(tab)).map(|(_, (session, _))| session.clone()).collect();
        self.lists.retain(|tab, (session, _)| self.leaders.contains_key(tab) || !runs.contains(session));
        self.lists.len() != before
    }
}

pub(super) struct Log {
    entries: Vec<Entry>,
    scroll: ScrollHandle,
    /// 줄마다 따로 그리지만 한 문서처럼 끌어 고르고 복사한다.
    select: TextSelectionHandle,
    /// 자주 다시 읽은 상태. 끝났는지와 걸린 시간을 바로 보인다.
    agent: Option<Subagent>,
    stamp: Stamp,
    /// `tail -f`처럼 끝을 따라가는지. 위로 굴리면 멈추고, 맨 아래로 돌아오거나 "맨 아래로"를 누르면 다시 켜진다.
    follow: bool,
}

fn stamp(path: &Path) -> Stamp {
    let shared = subagents::changing_file(path);
    let meta = std::fs::metadata(shared.as_deref().unwrap_or(path)).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// 사이드바 줄과 열린 탭을 맞춰 보는 이름. 팀원은 tmux 창, 서브에이전트는 기록 파일.
fn view_key(agent: &Subagent) -> String {
    agent
        .pane
        .as_ref()
        .map_or_else(|| agent.path.to_string_lossy().into_owned(), |p| p.key())
}

/// Whether `listed` is one of `team`. Claude Code writes a teammate's cozzle tab into its team file as a tmux
/// pane of the same number, and a real tmux can have a pane of that number too.
fn has_tab(listed: &Subagent, team: &[Subagent]) -> bool {
    let pane = listed.pane.as_ref().filter(|pane| pane.socket.is_none());
    pane.is_some_and(|pane| team.iter().any(|mate| mate.pane.as_ref().is_some_and(|own| own.id == pane.id)))
}

/// The small button at the right end of a row.
fn row_button(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .size(px(18.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .hover(|s| s.bg(theme::selection()))
}

/// 굴린 뒤에도 따라갈지. 위로(`dy` 양수) 굴리면 멈추고, 아래로 굴려 끝에 닿으면 다시 따라간다.
fn follow_after_scroll(offset: Pixels, max: Pixels, dy: Pixels) -> bool {
    dy <= px(0.) && -(offset + dy) >= max - px(FOLLOW_SLACK)
}

/// 맨 아래에 붙어 있는지. 아직 넘치지 않으면 붙은 것으로 본다.
fn at_bottom(scroll: &ScrollHandle) -> bool {
    let max = scroll.max_offset().y;
    -scroll.offset().y >= max - px(FOLLOW_SLACK)
}

impl CozzleApp {
    /// Whether the agent in terminal tab `tab` has subagents at work.
    pub(super) fn runs_subagents(&self, tab: usize) -> bool {
        self.sub.lists.get(&tab).is_some_and(|(_, agents)| agents.iter().any(|a| a.state.active()))
    }

    /// 보이는 진행 탭은 짧게, 서브에이전트 목록은 몇 초마다 다시 읽는다.
    pub(super) fn watch_subagents(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut tick: u32 = 0;
            loop {
                let lists_due = tick.is_multiple_of(LIST_EVERY);
                tick = tick.wrapping_add(1);
                let Ok((targets, viewers)) = this.update(cx, |this, cx| {
                    (
                        lists_due.then(|| this.subagent_targets(cx)),
                        this.viewer_targets(),
                    )
                }) else {
                    break;
                };
                if targets.is_some() || !viewers.is_empty() {
                    let (lists, reads) = cx
                        .background_spawn(async move {
                            let lists: Option<Lists> = targets.map(|targets| {
                                // One process snapshot for every tab, not one `ps` per tab.
                                let pids: Vec<u32> = targets
                                    .iter()
                                    .filter_map(|(_, process, ..)| Some(process.as_ref()?.1))
                                    .collect();
                                let starts = subagents::process_starts(&pids);
                                targets
                                    .into_iter()
                                    .map(|(tab, process, known, turn)| {
                                        let leader = process.as_ref().and_then(|(_, pid, _)| {
                                            let start = subagents::leader_start(&starts, *pid)?;
                                            Some(subagents::Leader { start, turn })
                                        });
                                        let session = process
                                            .and_then(|(agent, pid, cwd)| {
                                                subagents::tab_session(agent, pid, &cwd)
                                            })
                                            .or(known);
                                        let list = session.map(|s| {
                                            let agents = subagents::list(&s, leader);
                                            (s, agents)
                                        });
                                        (tab, list, leader.map(|l| l.start))
                                    })
                                    .collect()
                            });
                            let reads: Reads = viewers
                                .into_iter()
                                .map(|(tab, path, old, leader)| {
                                    let now = stamp(&path);
                                    let entries = (now != old).then(|| subagents::log(&path));
                                    (tab, subagents::agent(&path, leader), now, entries)
                                })
                                .collect();
                            (lists, reads)
                        })
                        .await;
                    let alive = this
                        .update(cx, |this, cx| this.apply_subagents(lists, reads, cx))
                        .is_ok();
                    if !alive {
                        break;
                    }
                }
                cx.background_executor().timer(LIVE).await;
            }
        })
        .detach();
    }

    /// What to list: each terminal tab's (id, agent id, process and folder, last session record,
    /// whether its turn is active).
    #[allow(clippy::type_complexity)]
    fn subagent_targets(
        &self,
        cx: &App,
    ) -> Vec<(usize, Option<(&'static str, u32, PathBuf)>, Option<PathBuf>, bool)> {
        let mut targets = Vec::new();
        for tab in self.workspaces.iter().flat_map(|ws| &ws.tabs) {
            let Some(terminal) = &tab.terminal else {
                continue;
            };
            let process = self.tab_recording_process(tab, terminal, cx);
            let known = self.sub.lists.get(&tab.id).map(|(s, _)| s.clone());
            if process.is_some() || known.is_some() {
                targets.push((tab.id, process, known, self.turn_active(tab.id)));
            }
        }
        targets
    }

    /// 화면에 보이는 진행 탭(보는 칸과 나눈 옆 칸)과 그 기록 파일.
    fn shown_viewers(&self) -> Vec<(usize, PathBuf)> {
        self.workspaces
            .iter()
            .enumerate()
            .flat_map(|(w, ws)| ws.tabs.iter().enumerate().map(move |(t, tab)| (w, t, tab)))
            .filter(|(w, t, tab)| tab.kind == TabKind::Subagent && self.is_shown(*w, *t))
            .filter_map(|(_, _, tab)| Some((tab.id, tab.file.clone()?)))
            .filter(|(_, path)| subagents::readable(path))
            .collect()
    }

    /// 그 진행 탭의 서브에이전트가 끝났는지. 목록(몇 초마다 다시 읽음)을 먼저 보고, 없으면 마지막으로 읽은 상태를 본다.
    /// 목록이 다시 돈다고 하면 다시 읽기 시작한다. An unknown state keeps reading: it may still be written.
    fn view_finished(&self, tab: usize, path: &Path) -> bool {
        let listed = self
            .sub
            .lists
            .values()
            .flat_map(|(_, agents)| agents)
            .find(|a| a.path == path)
            .map(|a| a.state);
        let read = self
            .sub
            .logs
            .get(&tab)
            .and_then(|l| l.agent.as_ref())
            .map(|a| a.state);
        listed.or(read).is_some_and(State::ended)
    }

    /// 보이는 진행 탭과 지난번에 읽은 기록 표시, 그 서브에이전트를 띄운 프로세스가 시작한 시각.
    /// 끝난 것은 처음 보일 때(`ensure_subagent_log`) 한 번 읽었으니 다시 읽지 않는다.
    fn viewer_targets(&self) -> Vec<(usize, PathBuf, Stamp, Option<subagents::Leader>)> {
        self.shown_viewers()
            .into_iter()
            .filter(|(tab, path)| !self.view_finished(*tab, path))
            .map(|(tab, path)| {
                let old = self.sub.logs.get(&tab).and_then(|log| log.stamp);
                let leader = self.leader_of(&path);
                (tab, path, old, leader)
            })
            .collect()
    }

    /// The agent in front of the terminal (`agent_cli` id), its pid and working folder.
    pub(super) fn tab_agent_process(
        tab: &crate::workspace::Tab,
        terminal: &Entity<TerminalState>,
        cx: &App,
    ) -> Option<(&'static str, u32, PathBuf)> {
        let agent = Self::terminal_cli(terminal, cx)?.id;
        let state = terminal.read(cx);
        let pid = state.foreground()?.pid();
        let cwd = state
            .cwd()
            .map_or_else(|| tab.cwd.clone(), Path::to_path_buf);
        Some((agent, pid, cwd))
    }

    /// `tab_agent_process`, but the process whose records tell about the agent (`recording_pid`).
    fn tab_recording_process(
        &self,
        tab: &crate::workspace::Tab,
        terminal: &Entity<TerminalState>,
        cx: &App,
    ) -> Option<(&'static str, u32, PathBuf)> {
        let (agent, _, cwd) = Self::tab_agent_process(tab, terminal, cx)?;
        Some((agent, self.recording_pid(terminal, cx)?, cwd))
    }

    /// The agent process of the tab that started the subagent with this record.
    pub(super) fn leader_of(&self, path: &Path) -> Option<subagents::Leader> {
        let (tab, _) = self
            .sub
            .lists
            .iter()
            .find(|(_, (_, agents))| agents.iter().any(|a| a.path == path))?;
        let start = *self.sub.leaders.get(tab)?;
        Some(subagents::Leader {
            start,
            turn: self.turn_active(*tab),
        })
    }

    /// The tab's agent is in a turn: working or waiting on the user.
    fn turn_active(&self, tab: usize) -> bool {
        self.agent_states.get(&tab).is_some_and(|t| t.state.in_turn())
    }

    fn rests_with_work(&self, tab: usize) -> bool {
        self.agent_states.get(&tab).is_some_and(|t| !t.state.in_turn())
    }

    pub(super) fn tasks_of(&self, tab: usize) -> &[Task] {
        self.agent_tasks.get(&tab).map(Vec::as_slice).unwrap_or_default()
    }

    /// The commands, monitors and other work without a record, which get rows of their own.
    fn command_tasks(&self, tab: usize) -> Vec<&Task> {
        let agents = self.sub.lists.get(&tab).map(|(_, agents)| agents.as_slice()).unwrap_or_default();
        let has_row = |task: &Task| task.is_subagent() || agents.iter().any(|a| a.id == task.id);
        self.tasks_of(tab).iter().filter(|task| !has_row(task)).collect()
    }

    fn apply_subagents(&mut self, lists: Option<Lists>, reads: Reads, cx: &mut Context<Self>) {
        let mut changed = false;
        for (tab, list, leader) in lists.into_iter().flatten() {
            match leader {
                Some(leader) => self.sub.leaders.insert(tab, leader),
                None => self.sub.leaders.remove(&tab),
            };
            let list = list.filter(|(_, agents)| !agents.is_empty());
            if self.sub.lists.get(&tab) != list.as_ref() {
                changed = true;
                match list {
                    Some(list) => self.sub.lists.insert(tab, list),
                    None => self.sub.lists.remove(&tab),
                };
            }
        }
        for (tab, agent, stamp, entries) in reads {
            let log = self.log_for(tab, cx);
            if log.agent != agent {
                log.agent = agent;
                changed = true;
            }
            log.stamp = stamp;
            if let Some(entries) = entries {
                changed |= self.set_log(tab, entries, cx);
            }
        }
        // 닫힌 탭의 것은 버린다.
        let open: HashSet<usize> = self
            .workspaces
            .iter()
            .flat_map(|ws| ws.tabs.iter().map(|t| t.id))
            .collect();
        self.sub.lists.retain(|tab, _| open.contains(tab));
        self.sub.leaders.retain(|tab, _| open.contains(tab));
        self.sub.logs.retain(|tab, _| open.contains(tab));
        self.sub.folded.retain(|tab| open.contains(tab));
        changed |= self.sub.drop_moved();
        if changed {
            cx.notify();
        }
    }

    /// The list of tab `tab` as the watcher gives it.
    #[cfg(test)]
    pub(super) fn show_list(&mut self, tab: usize, session: PathBuf, agents: Vec<Subagent>, leader: SystemTime, cx: &mut Context<Self>) {
        self.apply_subagents(Some(vec![(tab, Some((session, agents)), Some(leader))]), Vec::new(), cx);
    }

    fn log_for(&mut self, tab: usize, cx: &mut App) -> &mut Log {
        self.sub.logs.entry(tab).or_insert_with(|| {
            let scroll = ScrollHandle::new();
            scroll.scroll_to_bottom();
            Log {
                entries: Vec::new(),
                scroll,
                select: TextSelectionHandle::new(String::new(), cx),
                agent: None,
                stamp: None,
                follow: true,
            }
        })
    }

    /// 진행을 바꾼다. 맨 아래를 보고 있었으면 `tail -f`처럼 따라 내려간다.
    /// 위로 올려 읽는 중이면 자리를 그대로 둔다.
    fn set_log(&mut self, tab: usize, entries: Vec<Entry>, cx: &mut App) -> bool {
        let log = self.log_for(tab, cx);
        if log.entries == entries {
            return false;
        }
        if log.follow {
            log.scroll.scroll_to_bottom();
        }
        log.entries = entries;
        true
    }

    /// 기록 칸을 `dy`만큼 굴렸다(양수면 위로). 위로 굴리면 따라가기를 멈추고, 끝까지 내리면 다시 따라간다.
    fn log_scrolled(&mut self, tab: usize, dy: Pixels) {
        if let Some(log) = self.sub.logs.get_mut(&tab) {
            let (offset, max) = (log.scroll.offset().y, log.scroll.max_offset().y);
            log.follow = follow_after_scroll(offset, max, dy);
        }
    }

    /// "맨 아래로": 끝으로 내리고 다시 따라간다.
    fn jump_to_bottom(&mut self, tab: usize) {
        if let Some(log) = self.sub.logs.get_mut(&tab) {
            log.follow = true;
            log.scroll.scroll_to_bottom();
        }
    }

    /// 디버그 빌드의 `COZZLE_TEST_INPUT` `scroll-log dy` / `jump-bottom`: 보는 진행 탭을 굴리거나
    /// "맨 아래로"를 누른 것과 같다. 가려진 창은 그리지 않아 주입한 휠·누르기가 맞는 칸을 찾지 못해 둔다.
    #[cfg(debug_assertions)]
    pub(crate) fn debug_scroll_log(&mut self, dy: Option<f32>, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab_id() else {
            return;
        };
        match dy {
            Some(dy) => {
                // 휠 처리기처럼 굴리기 전 자리로 판단하고 나서 굴린다.
                self.log_scrolled(tab, px(dy));
                if let Some(log) = self.sub.logs.get(&tab) {
                    let (offset, max) = (log.scroll.offset(), log.scroll.max_offset().y);
                    let y = (offset.y + px(dy)).clamp(-max, px(0.));
                    log.scroll.set_offset(point(offset.x, y));
                }
            }
            None => self.jump_to_bottom(tab),
        }
        cx.notify();
    }

    /// 진행 탭이 처음 보이면 바로 읽는다. 그 뒤로는 `watch_subagents`가 읽는다.
    pub(super) fn ensure_subagent_log(&mut self, cx: &mut App) {
        for (id, path) in self.shown_viewers() {
            if !self.sub.logs.contains_key(&id) {
                let leader = self.leader_of(&path);
                let log = self.log_for(id, cx);
                log.stamp = stamp(&path);
                log.agent = subagents::agent(&path, leader);
                self.set_log(id, subagents::log(&path), cx);
            }
        }
    }

    /// `cozzle agents`: reads the tab state here and returns the process and file reads to run off the main thread.
    pub(super) fn subagents_json(
        &self,
        w: usize,
        t: usize,
        cx: &App,
    ) -> impl FnOnce() -> serde_json::Value + Send + 'static {
        let tab = &self.workspaces[w].tabs[t];
        let process = tab
            .terminal
            .as_ref()
            .and_then(|terminal| self.tab_recording_process(tab, terminal, cx));
        let known = self.sub.lists.get(&tab.id).map(|(s, _)| s.clone());
        let waiting = self.waiting_subagents();
        let turn = self.turn_active(tab.id);
        let team = self.team(tab.id, cx);
        let tasks: Vec<_> = self.command_tasks(tab.id).into_iter().map(task_json).collect();
        move || {
            let mut value = subagents_value(process, known, turn, &waiting, team);
            if let Some(list) = value.as_array_mut() {
                list.extend(tasks);
            }
            value
        }
    }

    /// Ids of subagents whose permission request or question waits for the user.
    fn waiting_subagents(&self) -> HashSet<String> {
        self.asks
            .iter()
            .filter(|a| a.is_for_user())
            .filter_map(|a| a.ask.agent_id())
            .map(str::to_owned)
            .collect()
    }
}

/// A command or monitor in the list of `cozzle agents`.
fn task_json(task: &Task) -> serde_json::Value {
    serde_json::json!({
        "id": task.id,
        "name": task_name(task),
        "kind": task.kind.as_deref().unwrap_or("task"),
        "state": State::Running.label(),
        "elapsed": subagents::elapsed_label(task_time(task)),
        "command": task.command,
    })
}

fn subagents_value(
    process: Option<(&'static str, u32, PathBuf)>,
    known: Option<PathBuf>,
    turn: bool,
    waiting: &HashSet<String>,
    team: Vec<Subagent>,
) -> serde_json::Value {
        let leader = process.as_ref().and_then(|(_, pid, _)| {
            let start = subagents::leader_start(&subagents::process_starts(&[*pid]), *pid)?;
            Some(subagents::Leader { start, turn })
        });
        let process =
            process.and_then(|(agent, pid, cwd)| subagents::tab_session(agent, pid, &cwd));
        let agents = process
            .or(known)
            .map(|session| subagents::list(&session, leader))
            .unwrap_or_default();
        serde_json::Value::Array(
            team.iter()
                .chain(agents.iter().filter(|a| !has_tab(a, &team)))
                .map(|a| {
                    // cozzle does not know when a teammate in a tab started.
                    if let Some(tab) = a.pane.as_ref().and_then(Pane::tab) {
                        return serde_json::json!({
                            "id": a.id,
                            "name": a.name,
                            "kind": a.kind,
                            "state": a.state.label(),
                            "tab": tab,
                        });
                    }
                    serde_json::json!({
                        "id": a.id,
                        "name": a.name,
                        "kind": a.kind,
                        "state": a.state.shown(&a.id, waiting).label(),
                        "elapsed": subagents::elapsed_label(a.elapsed),
                        "parent": a.parent,
                    })
                })
                .collect(),
        )
}

impl CozzleApp {
    /// The teammates of the agent in tab `lead` that run in tabs of their own, as rows of its subagent list.
    fn team(&self, lead: usize, cx: &App) -> Vec<Subagent> {
        let Some((w, _)) = self.find_tab(lead) else {
            return Vec::new();
        };
        let ws = &self.workspaces[w];
        let row = |t: usize| {
            let tab = &ws.tabs[t];
            let agent = tab.terminal.as_ref().and_then(|terminal| terminal.read(cx).foreground());
            let kind = agent.and_then(|p| crate::agent_state::teammate_type(p.argv()));
            Subagent {
                id: format!("tab-{}", tab.id),
                name: tab_label(tab, cx).to_string(),
                kind: kind.unwrap_or("teammate").to_owned(),
                state: self.teammate_state(tab.id),
                started: SystemTime::UNIX_EPOCH,
                elapsed: Duration::ZERO,
                path: PathBuf::new(),
                pane: Some(Pane::of_tab(tab.id)),
                parent: None,
                depth: 1,
            }
        };
        ws.team(lead).map(row).collect()
    }

    /// The state of the teammate in tab `tab`, from the same signs as the state of any agent tab. A teammate
    /// that waits for new instructions is done; one with subagents or background work of its own is not.
    fn teammate_state(&self, tab: usize) -> State {
        use crate::agent_state::State as Turn;
        let turn = self.team_turns.get(&tab).copied().unwrap_or_default();
        match self.agent_states.get(&tab).map(|t| &t.state) {
            Some(Turn::Waiting { .. }) => State::Waiting,
            Some(Turn::Busy | Turn::Background) => State::Running,
            None if self.runs_subagents(tab) || turn.is_working() => State::Running,
            None if turn.has_failed() => State::Failed,
            None if turn.is_finished() => State::Done,
            None => State::Unknown,
        }
    }

    fn finished_teammates(&self, lead: usize) -> Vec<usize> {
        let Some((w, _)) = self.find_tab(lead) else {
            return Vec::new();
        };
        let ws = &self.workspaces[w];
        ws.team(lead).map(|t| ws.tabs[t].id).filter(|id| self.teammate_state(*id) == State::Done).collect()
    }

    /// Closes the teammate tabs of `lead` that have finished, without the prompt about running programs: their
    /// agent still runs, but only waits. The states on screen are up to one poll old, so each one is read again
    /// first, and a teammate that got new instructions meanwhile stays. Without a report by OSC 7501 one whose
    /// terminal still prints stays too. `by`: the command that asked, with the
    /// tab it proved to come from.
    pub(super) fn close_finished_teammates(
        &mut self,
        lead: usize,
        by: Option<(Option<(usize, usize)>, crate::ipc::Reply)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> super::commands::Answer {
        use super::commands::Answer;
        let finished = self.finished_teammates(lead);
        let reply = match by {
            Some((me, reply)) => {
                let mut places = finished.iter().filter_map(|id| self.find_tab(*id));
                if let Err(error) = places.try_for_each(|(w, t)| self.check_end(me, w, t, cx)) {
                    return Answer::Now(Err(error));
                }
                Some(reply)
            }
            None => None,
        };
        let mut agents = self.agent_tabs(cx);
        agents.retain(|(tab, ..)| finished.contains(tab));
        let turns = self.team_turns.clone();
        cx.spawn_in(window, async move |this, cx| {
            // Tab id → whether its agent itself said so (OSC 7501).
            let resting: HashMap<usize, bool> = cx
                .background_spawn(async move {
                    let rests = |(tab, pid, .., status): (usize, Option<u32>, _, _, _, bool)| {
                        let mut turn = turns.get(&tab).copied().unwrap_or_default();
                        let report = agent_report(tab, pid, status);
                        turn.step(&report, false);
                        turn.is_finished().then_some((tab, report.exact))
                    };
                    agents.into_iter().filter_map(rests).collect()
                })
                .await;
            let closed = this.update_in(cx, |this, window, cx| {
                let mut closing = this.finished_teammates(lead);
                closing.retain(|id| {
                    let output = crate::term_activity::times(*id).output;
                    let prints = crate::agent_state::is_printing(output, std::time::Instant::now());
                    let rests = resting.get(id).is_some_and(|exact| *exact || !prints);
                    finished.contains(id) && (rests || this.at_shell(*id, cx))
                });
                if let Some((w, _)) = this.find_tab(lead) {
                    let shown = this.active_tab_id();
                    this.close_tabs_now(w, |_, id| closing.contains(&id), cx);
                    if this.active_tab_id() != shown {
                        this.focus_active(window, cx);
                    }
                }
                cx.notify();
                closing
            });
            if let (Some(reply), Ok(closed)) = (reply, closed) {
                reply.try_send(Ok(serde_json::json!({ "closed": closed }))).ok();
            }
        })
        .detach();
        Answer::Later
    }

    /// A click on a row: goes to the tab of a teammate, opens a running subagent of Claude Code in the terminal of
    /// its agent, where the user can type to it, and shows any other in a tab of its own.
    pub(super) fn open_subagent(
        &mut self,
        workspace: usize,
        agent: &Subagent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((w, t)) = agent.pane.as_ref().and_then(Pane::tab).and_then(|id| self.find_tab(id)) {
            self.select_tab(w, t);
            self.focus_active(window, cx);
        } else if let Some(lead) = self.terminal_for(agent, cx) {
            self.open_in_terminal(lead, agent, window, cx);
        } else {
            self.open_agent_tab(workspace, agent, window, cx);
        }
    }

    /// Shows a subagent in a tab of its own, open or new. A new tab joins the sub-workspace of its leader and
    /// shows in the pane beside it (`show_beside`). A teammate in a tmux window gets a terminal tab attached to
    /// that window, the others a progress tab.
    pub(super) fn open_agent_tab(
        &mut self,
        workspace: usize,
        agent: &Subagent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = view_key(agent);
        let open = self.workspaces.iter().enumerate().find_map(|(w, ws)| {
            ws.tabs
                .iter()
                .position(|t| tab_view_key(t).as_ref() == Some(&key))
                .map(|t| (w, t))
        });
        let (w, t) = open.unwrap_or_else(|| {
            let ws = &mut self.workspaces[workspace];
            let mut tab = match &agent.pane {
                Some(pane) => {
                    let mut tab = crate::workspace::Tab::new(TabKind::Shell, ws.root.clone());
                    tab.startup = Some(format!("{}\n", pane.attach_command()));
                    tab.attach = Some(pane.key());
                    tab
                }
                None => {
                    let mut tab = crate::workspace::Tab::new(TabKind::Subagent, ws.root.clone());
                    tab.file = Some(agent.path.clone());
                    tab
                }
            };
            tab.title = Some(agent.name.clone());
            let at = if workspace == self.active_workspace {
                (self.active_tab + 1).min(ws.tabs.len())
            } else {
                ws.tabs.len()
            };
            ws.tabs.insert(at, tab);
            ws.open = true;
            (workspace, at)
        });
        let id = self.workspaces[w].tabs[t].id;
        // 리더(이 서브에이전트를 띄운 탭)와, 같은 리더의 다른 서브에이전트·팀원 탭.
        let (leader, mates) = match self.sub.lists.iter().find(|(_, (_, agents))| {
            agents.iter().any(|a| view_key(a) == key)
        }) {
            Some((&leader, (_, agents))) => {
                let keys: HashSet<String> = agents.iter().map(view_key).collect();
                let mates: Vec<usize> = self.workspaces[w]
                    .tabs
                    .iter()
                    .filter(|tab| tab_view_key(tab).is_some_and(|k| keys.contains(&k)))
                    .map(|tab| tab.id)
                    .collect();
                (Some(leader), mates)
            }
            None => (None, Vec::new()),
        };
        if let Some(leader) = leader.filter(|_| open.is_none()) {
            self.place_with(id, leader);
        }
        self.show_beside(id, leader, &mates);
        self.focus_active(window, cx);
    }

    /// 보고 있는 탭이 보이는 서브에이전트(`view_key`).
    fn viewing_key(&self) -> Option<String> {
        self.workspaces
            .get(self.active_workspace)
            .and_then(|ws| ws.tabs.get(self.active_tab))
            .and_then(tab_view_key)
    }

    /// The rows under a tab and how deep each is: its teammates in tabs, each with its own subagents, then the
    /// subagents from its records.
    fn sidebar_agents(&self, tab_id: usize, cx: &App) -> Vec<(Cow<'_, Subagent>, usize)> {
        let team = self.team(tab_id, cx);
        let listed = self.listed_agents(tab_id).into_iter().filter(|(a, _)| !has_tab(a, &team));
        let listed: Vec<_> = listed.map(|(a, indent)| (Cow::Borrowed(a), indent)).collect();
        let mut rows = Vec::new();
        for mate in team {
            let own = mate.pane.as_ref().and_then(Pane::tab).map(|id| self.listed_agents(id)).unwrap_or_default();
            rows.push((Cow::Owned(mate), 0));
            rows.extend(own.into_iter().map(|(a, indent)| (Cow::Borrowed(a), (indent + 1).min(SUB_INDENT_MAX))));
        }
        rows.extend(listed);
        rows
    }

    /// 사이드바에 남길 서브에이전트와 들여 쓸 단계.
    fn listed_agents(&self, tab_id: usize) -> Vec<(&Subagent, usize)> {
        let Some((_, all)) = self.sub.lists.get(&tab_id) else {
            return Vec::new();
        };
        let open: HashSet<String> = self
            .workspaces
            .iter()
            .flat_map(|ws| ws.tabs.iter().filter_map(tab_view_key))
            .collect();
        sidebar_rows(all, &open, SystemTime::now())
    }

    /// 사이드바 줄 오른쪽 클릭: 기록 탭이 없으면 "기록 보기", 있으면 "기록 탭 닫기".
    fn subagent_menu(&self, workspace: usize, agent: &Subagent) -> Vec<crate::menu::Entry<Self>> {
        let key = view_key(agent);
        let open = self
            .workspaces
            .iter()
            .flat_map(|ws| &ws.tabs)
            .find(|t| tab_view_key(t).as_ref() == Some(&key))
            .map(|t| t.id);
        let entry = match open {
            Some(id) => crate::menu::item(
                tr("agent.subagent.close_log"),
                move |this: &mut Self, _, cx| {
                    if let Some((w, _)) = this.find_tab(id) {
                        this.close_tabs(w, |_, tab| tab == id, cx);
                    }
                    cx.notify();
                },
            ),
            None => {
                let agent = agent.clone();
                crate::menu::item(
                    tr("agent.subagent.view_log"),
                    move |this: &mut Self, window, cx| {
                        this.open_agent_tab(workspace, &agent, window, cx);
                        cx.notify();
                    },
                )
            }
        };
        vec![entry]
    }

    /// How many rows `subagent_rows` draws under a tab, without building them.
    pub(super) fn subagent_row_count(&self, tab_id: usize, cx: &App) -> usize {
        match self.sidebar_agents(tab_id, cx).len() {
            0 => self.command_tasks(tab_id).len(),
            _ if self.sub.folded.contains(&tab_id) => 1,
            agents => agents + 1 + self.command_tasks(tab_id).len(),
        }
    }

    /// 사이드바 탭 행 아래의 서브에이전트 목록. 접으면 머리 줄만 남는다.
    pub(super) fn subagent_rows(
        &self,
        workspace: usize,
        tab_id: usize,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let viewing = self.viewing_key();
        let agents = self.sidebar_agents(tab_id, cx);
        if agents.is_empty() {
            return self.task_rows(tab_id, cx);
        }
        let folded = self.sub.folded.contains(&tab_id);
        let waiting = self.waiting_subagents();
        let now = SystemTime::now();
        let finished = self.finished_teammates(tab_id).len();
        // Folded, the row of the tab in view is hidden, so the header carries the selection.
        let hides_current = folded && agents.iter().any(|(a, _)| viewing.as_ref() == Some(&view_key(a)));
        let (hides_wait, unread) = if folded { self.folded_team(&agents, &waiting) } else { (false, 0) };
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
            .when(hides_current, |h| h.bg(theme::selection()))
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
            .when(hides_wait, |h| {
                h.child(
                    div()
                        .id(("subagents-wait", tab_id))
                        .flex_none()
                        .tooltip(tip(tr("agent.subagent.tip.waiting")))
                        .child(icon("hand", 11., theme::modified())),
                )
            })
            .child(div().flex_1().min_w(px(0.)).truncate().child(header_text(&agents)))
            .children((unread > 0).then(|| unread_badge(unread)))
            .when(finished > 0, |h| {
                let label = tr_args("agent.subagent.close_finished", &[("n", &finished)]);
                h.child(
                    row_button(("close-finished", tab_id))
                        .relative()
                        .tooltip(move |_, cx| cx.new(|_| Tip(label.clone().into())).into())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.close_finished_teammates(tab_id, None, window, cx);
                        }))
                        .child(icon("list-x", 12., theme::text_secondary())),
                )
            });
        let mut rows = vec![header.into_any_element()];
        if folded {
            return rows;
        }
        for (agent, indent) in agents {
            let agent = agent.as_ref();
            let current = viewing.as_ref() == Some(&view_key(agent));
            let mate = agent.pane.as_ref().and_then(Pane::tab).and_then(|id| self.find_tab(id));
            let state = agent.state.shown(&agent.id, &waiting);
            let color = state_color(state);
            let mark = match (state_icon(state), &agent.pane) {
                // cozzle does not know the state of a teammate in a real tmux.
                (_, Some(pane)) if pane.tab().is_none() => {
                    icon("terminal", 11., theme::accent()).into_any_element()
                }
                // Its turn is over, like the agent tab's own icon.
                _ if mate.is_some_and(|(w, t)| self.rests_with_work(self.workspaces[w].tabs[t].id)) => {
                    icon("clock", 11., theme::text_muted()).into_any_element()
                }
                // Turns while it works, like the agent tab's own icon.
                (SPINNER, _) => spinner(
                    SharedString::from(format!("subagent-busy-{tab_id}-{}", agent.id)),
                    11.,
                    color,
                )
                .into_any_element(),
                (name, _) => icon(name, 11., color).into_any_element(),
            };
            let clicked = agent.clone();
            let name = match mate.filter(|&(w, t)| {
                self.renaming == Some((self.workspaces[w].tabs[t].id, RenamePlace::Sidebar))
            }) {
                Some(_) => Input::new(&self.rename_input).into_any_element(),
                None => agent.name.clone().into_any_element(),
            };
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
                        .pl(px(40. + SUB_INDENT * indent as f32))
                        .pr(px(6.))
                        .rounded(px(6.))
                        .text_size(px(12.))
                        .when(current, |row| row.bg(theme::selection()))
                        .relative()
                        .when(!current, |row| {
                            row.child(crate::motion::hover_fill(rgba(0xFFFFFF0F), 6.))
                        })
                        .tooltip({
                            let tip = row_tip(agent, state, now);
                            move |_, cx| cx.new(|_| Tip(tip.clone().into())).into()
                        })
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener({
                                let agent = agent.clone();
                                move |this, event: &MouseDownEvent, _, cx| {
                                    let mate = agent.pane.as_ref().and_then(Pane::tab);
                                    let entries = match mate.and_then(|id| this.find_tab(id)) {
                                        Some((w, t)) => this.tab_menu(w, t, RenamePlace::Sidebar, cx),
                                        None => this.subagent_menu(workspace, &agent),
                                    };
                                    this.open_menu(event.position, entries, cx);
                                }
                            }),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.open_subagent(workspace, &clicked, window, cx);
                            cx.notify();
                        }))
                        .child(mark)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_color(if state.active() {
                                    theme::text()
                                } else {
                                    theme::text_secondary()
                                })
                                .child(name),
                        )
                        .when_some(mate, |row, (w, t)| self.teammate_row(row, w, t, current, cx)),
                    appear,
                )
                .into_any_element(),
            );
        }
        rows.extend(self.task_rows(tab_id, cx));
        rows
    }

    /// One row per command or monitor of the agent. Claude Code shows and stops them itself (`/tasks`), and typing
    /// that for the user could land in text they have not sent, so the row goes to the terminal and its tooltip says how.
    fn task_rows(&self, tab_id: usize, cx: &Context<Self>) -> Vec<AnyElement> {
        let row = |task: &Task| {
            let tip = format!("{}\n{}", task_line(task), tr("agent.task.manage"));
            div()
                .id(SharedString::from(format!("task-{tab_id}-{}", task.id)))
                .h(px(SUB_ROW_HEIGHT))
                .flex()
                .items_center()
                .gap(px(6.))
                .pl(px(40.))
                .pr(px(6.))
                .rounded(px(6.))
                .text_size(px(12.))
                .relative()
                .child(crate::motion::hover_fill(rgba(0xFFFFFF0F), 6.))
                .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone().into())).into())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.go_to(&crate::notify::Target::Tab(tab_id), window, cx);
                }))
                .child(icon("terminal", 11., theme::text_muted()))
                .child(div().flex_1().min_w(px(0.)).truncate().text_color(theme::text_secondary()).child(task_name(task)))
                .into_any_element()
        };
        self.command_tasks(tab_id).into_iter().map(row).collect()
    }

    /// What a folded list hides that the user has to know, as for a folded sub-workspace (`folded_state`): whether
    /// a row waits for the user, and the unread notifications of the teammates.
    fn folded_team(&self, agents: &[(Cow<'_, Subagent>, usize)], waiting: &HashSet<String>) -> (bool, usize) {
        let waits = agents.iter().any(|(a, _)| a.state.shown(&a.id, waiting) == State::Waiting);
        let tabs = agents.iter().filter_map(|(a, _)| a.pane.as_ref()?.tab());
        (waits, tabs.map(|id| self.tab_unread(id)).sum())
    }

    /// What the row of a teammate has as the row of a tab: it drags into a pane, and shows its number key, its
    /// unread notifications and a close button.
    fn teammate_row(&self, row: Stateful<Div>, w: usize, t: usize, current: bool, cx: &Context<Self>) -> Stateful<Div> {
        let tab = &self.workspaces[w].tabs[t];
        let (id, label, unread) = (tab.id, tab_label(tab, cx), self.tab_unread(tab.id));
        let group = SharedString::from(format!("sidebar-tab-{id}"));
        let dragged = DraggedTab {
            id,
            workspace: w,
            // No place among the rows of the list, so the list does not make room for it.
            index: usize::MAX,
            pane: self.workspaces[w].layout.pane_of(id).unwrap_or(0),
            place: RenamePlace::Sidebar,
            label,
        };
        row.group(group.clone())
            .on_drag(dragged, |tab, grab, _, cx| tab_motion::DragPreview::shown(tab.label.clone(), grab, cx))
            .when(!current && self.is_shown(w, t), |row| row.bg(rgba(0xFFFFFF0A)))
            .when(w == self.active_workspace, |row| row.children(self.number_badge(t)))
            .child(
                row_button(("sidebar-close-tab", id))
                    .relative()
                    .tooltip(tip(tr("common.close_tab")))
                    .children((unread > 0).then(|| unread_badge(unread).group_hover(group.clone(), |s| s.invisible())))
                    .when(!current || unread > 0, |d| d.invisible().group_hover(group, |s| s.visible()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_tabs(w, |_, tab| tab == id, cx);
                        this.focus_active(window, cx);
                        cx.notify();
                    }))
                    .child(icon("x", 10., theme::text_muted())),
            )
    }

    /// 서브에이전트 진행 보기 탭 본문. 터미널 탭처럼 보이되 입력은 받지 않는다.
    pub(super) fn render_subagent(
        &self,
        tab: &crate::workspace::Tab,
        cx: &Context<Self>,
    ) -> AnyElement {
        let log = self.sub.logs.get(&tab.id);
        let View {
            title,
            detail,
            lines,
            tone,
            background,
        } = self.subagent_view(tab);
        let follow = log.is_none_or(|l| l.follow);
        // 넓이가 바뀌어 줄이 다시 감겨도 끝에 붙어 있게 한다.
        if let Some(log) = log.filter(|l| l.follow && !at_bottom(&l.scroll)) {
            log.scroll.scroll_to_bottom();
        }
        let font = px(self.settings.terminal_font_size);
        let body = lines.into_iter().enumerate().map(|(i, line)| {
            let text_id = SharedString::from(format!("subagent-line-{}-{i}", tab.id));
            let text = match log {
                Some(log) => SelectableText::with_handle(text_id, log.select.clone(), line.text)
                    .document_order(i as u64),
                None => SelectableText::new(text_id, line.text),
            };
            div()
                .flex()
                .items_start()
                .min_w(px(0.))
                .when(line.indent, |row| row.pl(font * 1.2))
                .child(
                    div()
                        .flex_shrink_0()
                        .w(font * 1.8)
                        .text_color(line.mark.map_or(line.color, |(_, c)| c))
                        .child(line.mark.map_or("", |(m, _)| m)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_color(line.color)
                        .child(text),
                )
                .into_any_element()
        });
        let badge = div()
            .id(("subagent-badge", tab.id))
            .flex_shrink_0()
            .px(px(8.))
            .h(px(theme::CONTROL_H))
            .flex()
            .items_center()
            .rounded(px(theme::RADIUS_CONTROL))
            .border_1()
            .border_color(rgba(0xFFFFFF1F))
            .text_size(px(theme::TEXT_CAPTION))
            .text_color(tone.dim)
            .child(tr("agent.subagent.read_only"))
            .tooltip(|_, cx| {
                cx.new(|_| Tip(tr("agent.subagent.read_only_badge").into()))
                    .into()
            });
        // 머리 줄은 앱 글꼴·크기로 그린다. 제목만 줄어들고(말줄임) 종류·상태·시간과 배지는 제 폭을 지킨다.
        let header = div()
            .flex_shrink_0()
            .h(px(theme::ROW_H))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .border_b_1()
            .border_color(rgba(0xFFFFFF14))
            .font_family(theme::UI_FONT)
            .text_size(px(theme::TEXT))
            .child(
                div()
                    .min_w(px(0.))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .when_some(detail, |row, detail| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_size(px(theme::TEXT_CAPTION))
                        .text_color(tone.dim)
                        .child(detail),
                )
            })
            .child(div().flex_1())
            .child(badge);
        let mut view = div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .relative()
            .bg(background)
            .font_family(theme::mono_font())
            .text_size(font)
            .text_color(tone.text)
            .child(header)
            .child(
                div()
                    .id(("subagent-log", tab.id))
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .when_some(log, |list, log| list.track_scroll(&log.scroll))
                    // 위로 올리면 따라가기를 멈추고 "맨 아래로"를 보인다. 끝까지 내리면 다시 따라간다.
                    .on_scroll(cx.listener({
                        let id = tab.id;
                        move |this, event: &ScrollEvent, window, cx| {
                            let dy = event.delta.pixel_delta(window.line_height()).y;
                            this.log_scrolled(id, dy);
                            cx.notify();
                        }
                    }))
                    .px(px(12.))
                    .py(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(body),
            );
        if !follow {
            let id = tab.id;
            view = view.child(
                div()
                    .absolute()
                    .bottom(px(16.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .id(("subagent-follow", tab.id))
                            .px(px(12.))
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .rounded_full()
                            .bg(theme::popover())
                            .border_1()
                            .border_color(theme::border())
                            .shadow_lg()
                            .cursor_pointer()
                            .font_family(theme::UI_FONT)
                            .text_size(px(12.))
                            .text_color(theme::text())
                            .child(icon("arrow-down", 12., theme::text()))
                            .child(tr("agent.subagent.jump_bottom"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.jump_to_bottom(id);
                                cx.notify();
                            })),
                    ),
            );
        }
        view.into_any_element()
    }
}

/// Lines of the tooltip that names what is left. More of them would not fit.
const TIP_TASKS: usize = 6;

fn task_name(task: &Task) -> String {
    [&task.title, task.command.as_ref().unwrap_or(&task.id), &task.id].into_iter().find(|t| !t.is_empty()).cloned().unwrap_or_default()
}

fn task_time(task: &Task) -> Duration {
    Duration::from_millis(crate::agent_state::now_ms().saturating_sub(task.since))
}

/// What it is and for how long it has run.
fn task_line(task: &Task) -> String {
    format!("{} · {}", task_name(task), subagents::elapsed_text(task_time(task)))
}

/// The tooltip of a tab whose turn is over while background work goes on: what is left and since when.
pub(super) fn tasks_tip(tasks: &[Task]) -> String {
    let more = tasks.len().saturating_sub(TIP_TASKS);
    let head = tr("agent.state.background_tip").to_owned();
    let named = tasks.iter().take(TIP_TASKS).map(task_line);
    let rest = (more > 0).then(|| format!("+{more}"));
    std::iter::once(head).chain(named).chain(rest).collect::<Vec<_>>().join("\n")
}

/// 진행 보기에 그릴 것. 화면과 디버그 상태 덤프가 같이 쓴다.
struct View {
    title: String,
    detail: Option<String>,
    lines: Vec<Line>,
    tone: Tone,
    background: Rgba,
}

impl CozzleApp {
    fn subagent_view(&self, tab: &crate::workspace::Tab) -> View {
        let log = self.sub.logs.get(&tab.id);
        let agent = log.and_then(|l| l.agent.as_ref()).or_else(|| {
            let path = tab.file.as_ref()?;
            self.sub
                .lists
                .values()
                .flat_map(|(_, agents)| agents)
                .find(|a| &a.path == path)
        });
        let colors = theme::terminal_colors(self.settings.theme);
        let palette = colors.palette();
        let tone = Tone {
            text: term_rgb(colors.foreground()),
            dim: term_rgb(palette[8]),
            ok: term_rgb(palette[2]),
            error: term_rgb(palette[1]),
        };
        let title = agent
            .map(|a| a.name.clone())
            .or_else(|| tab.title.clone())
            .unwrap_or_default();
        let detail = agent.map(|a| {
            format!("{} · {}", a.kind, a.state.title())
        });
        let mut lines = Vec::new();
        match log {
            None => lines.push(Line::plain(tr("agent.subagent.log_loading"), tone.dim)),
            Some(log) if log.entries.is_empty() => {
                // 기록이 없어도 띄울 때 받은 설명은 보인다. 머리 줄 제목은 길면 잘린다.
                if let Some(a) = agent.filter(|a| a.name != a.kind) {
                    lines.push(Line {
                        mark: Some((">", tone.dim)),
                        indent: false,
                        text: a.name.clone(),
                        color: tone.dim,
                    });
                }
                lines.push(Line::plain(tr(empty_note(log.stamp.is_some())), tone.dim));
            }
            Some(log) => {
                for entry in &log.entries {
                    entry_lines(entry, &tone, &mut lines);
                }
            }
        }
        if let Some(a) = agent.filter(|a| a.state == State::Done) {
            let done = tr_args(
                "agent.subagent.finished",
                &[("t", &subagents::elapsed_text(a.elapsed))],
            );
            lines.push(Line {
                mark: Some(("⏺", tone.ok)),
                indent: false,
                text: done,
                color: tone.ok,
            });
        }
        View {
            title,
            detail,
            lines,
            tone,
            background: term_rgb(colors.background()),
        }
    }

    /// 디버그 빌드의 화면 확인용(`COZZLE_TEST_INPUT`의 `dump`): 탭, 사이드바 서브에이전트 줄,
    /// 보이는 진행 보기의 줄·색·따라가기·배지.
    #[cfg(debug_assertions)]
    pub(crate) fn subagent_dump(&self, cx: &App) -> serde_json::Value {
        use serde_json::json;
        let hex = |c: Rgba| {
            let byte = |v: f32| (v * 255.).round() as u8;
            format!("#{:02x}{:02x}{:02x}", byte(c.r), byte(c.g), byte(c.b))
        };
        let ws = &self.workspaces[self.active_workspace];
        let tabs: Vec<_> = ws
            .tabs
            .iter()
            .enumerate()
            .map(|(t, tab)| {
                json!({
                    "id": tab.id,
                    "kind": tab.kind.label(),
                    "title": tab.title,
                    "attach": tab.attach,
                    "active": t == self.active_tab,
                    "visibility": self.visibility(self.active_workspace, t),
                    "screen": tab.terminal.as_ref().map(|term| term.read(cx).frame().text()),
                })
            })
            .collect();
        let sidebar: Vec<_> = ws
            .tabs
            .iter()
            .filter(|tab| !self.sidebar_agents(tab.id, cx).is_empty())
            .map(|tab| {
                let viewing = self.viewing_key();
                let rows: Vec<_> = self
                    .sidebar_agents(tab.id, cx)
                    .into_iter()
                    .map(|(a, indent)| {
                        let a = a.as_ref();
                        let state = a.state.shown(&a.id, &self.waiting_subagents());
                        json!({
                            "name": a.name,
                            "indent": indent,
                            "kind": a.kind,
                            "state": state.label(),
                            "tip": row_tip(a, state, SystemTime::now()),
                            "pane": a.pane.as_ref().map(|p| p.attach_command()),
                            "current": viewing.as_ref() == Some(&view_key(a)),
                        })
                    })
                    .collect();
                let header = header_text(&self.sidebar_agents(tab.id, cx));
                json!({ "tab": tab.id, "header": header, "rows": rows })
            })
            .collect();
        let views: Vec<_> = ws
            .tabs
            .iter()
            .enumerate()
            .filter(|(t, tab)| {
                tab.kind == TabKind::Subagent && self.is_shown(self.active_workspace, *t)
            })
            .map(|(_, tab)| {
                let view = self.subagent_view(tab);
                let log = self.sub.logs.get(&tab.id);
                json!({
                    "tab": tab.id,
                    "title": view.title,
                    "detail": view.detail,
                    "badge": tr("agent.subagent.read_only"),
                    "font": theme::mono_font(),
                    "background": hex(view.background),
                    "foreground": hex(view.tone.text),
                    "following": log.is_none_or(|l| l.follow),
                    "log_bounds": log.map(|l| l.scroll.bounds()).map(|b| [
                        f32::from(b.origin.x), f32::from(b.origin.y),
                        f32::from(b.size.width), f32::from(b.size.height),
                    ]),
                    "jump_pill": log.is_some_and(|l| !l.follow).then(|| tr("agent.subagent.jump_bottom")),
                    "scroll": log.map(|l| [f32::from(l.scroll.offset().y), f32::from(l.scroll.max_offset().y)]),
                    "lines": view.lines.iter().map(|l| json!({
                        "mark": l.mark.map(|(m, _)| m),
                        "mark_color": l.mark.map(|(_, c)| hex(c)),
                        "text": l.text,
                        "color": hex(l.color),
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!({
            "tabs": tabs,
            "split": self.is_split(),
            "sidebar": sidebar,
            "views": views,
        })
    }

    /// 디버그 빌드의 `COZZLE_TEST_INPUT` `open-subagent <이름>`: 사이드바 줄을 누른 것과 같다.
    #[cfg(debug_assertions)]
    pub(crate) fn open_subagent_named(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = self.workspaces.iter().enumerate().find_map(|(w, ws)| {
            ws.tabs.iter().find_map(|tab| {
                let (_, agents) = self.sub.lists.get(&tab.id)?;
                agents
                    .iter()
                    .find(|a| a.name == name)
                    .map(|a| (w, a.clone()))
            })
        });
        if let Some((w, agent)) = found {
            self.open_subagent(w, &agent, window, cx);
            cx.notify();
        }
    }
}

/// 사이드바 줄: 도는 것, 끝난 지 `RECENT` 안인 것, 기록 탭이 열린 것(`open`, `view_key`)만 남긴다.
/// `all`은 부모 뒤에 자식이 오는 순서(`subagents::list`)다.
/// 들여 쓰기는 보이는 조상 줄 수만큼이라, 부모 줄이 빠지면 자식이 그만큼 왼쪽으로 온다.
fn sidebar_rows<'a>(
    all: &'a [Subagent],
    open: &HashSet<String>,
    now: SystemTime,
) -> Vec<(&'a Subagent, usize)> {
    // 끝난 것은 걸린 시간이 기록이 멈춘 때까지라 시작 + 걸린 시간이 끝난 시각이다.
    let recent = |a: &Subagent| {
        now.duration_since(a.started + a.elapsed)
            .is_ok_and(|ago| ago <= RECENT)
    };
    let shown: Vec<&Subagent> = all
        .iter()
        .filter(|a| a.state.active() || recent(a) || open.contains(&view_key(a)))
        .collect();
    let ids: HashSet<&str> = shown.iter().map(|a| a.id.as_str()).collect();
    shown
        .iter()
        .map(|a| {
            let mut indent = 0;
            let mut at = a.parent.as_deref();
            while let Some(parent) = at.filter(|p| ids.contains(p) && indent < SUB_INDENT_MAX) {
                indent += 1;
                at = all
                    .iter()
                    .find(|x| x.id == parent)
                    .and_then(|x| x.parent.as_deref());
            }
            (*a, indent)
        })
        .collect()
}

/// The list header: the count, and how many still run.
fn header_text(agents: &[(impl std::ops::Deref<Target = Subagent>, usize)]) -> String {
    let n = agents.len();
    match agents.iter().filter(|(a, _)| a.state.active()).count() {
        0 => tr_args("agent.subagent.header", &[("n", &n)]),
        running => tr_args(
            "agent.subagent.header_running",
            &[("n", &n), ("r", &running)],
        ),
    }
}

/// Icon color of a state, the same colors as the agent tab's icon:
/// working blue, needs input yellow, failed red, the rest (done included) muted.
pub(super) fn state_color(state: State) -> Rgba {
    match state {
        State::Running => theme::accent(),
        State::Waiting => theme::modified(),
        State::Failed => theme::deleted(),
        State::Done | State::Cancelled | State::Unknown => theme::text_muted(),
    }
}

/// The icon a row starts with, the only place it shows its state (the tooltip says it in words).
/// `SPINNER` is drawn turning.
pub(super) fn state_icon(state: State) -> &'static str {
    match state {
        State::Running => SPINNER,
        State::Waiting => "hand",
        State::Done => "check",
        State::Failed => "circle-x",
        State::Cancelled => "ban",
        State::Unknown => "circle-question-mark",
    }
}

fn row_tip(agent: &Subagent, state: State, now: SystemTime) -> String {
    // cozzle does not know when a teammate in a tab started.
    if agent.pane.as_ref().is_some_and(|pane| pane.tab().is_some()) {
        return format!("{} · {}", agent.kind, state.title());
    }
    format!(
        "{} · {}",
        agent.kind,
        subagents::state_tip(agent, state, now)
    )
}

/// 열린 탭이 보이는 서브에이전트. `view_key`와 맞춰 본다.
fn tab_view_key(tab: &crate::workspace::Tab) -> Option<String> {
    match tab.kind {
        TabKind::Subagent => tab.file.as_ref().map(|f| f.to_string_lossy().into_owned()),
        _ if tab.team_lead().is_some() => Some(Pane::of_tab(tab.id).key()),
        _ => tab.attach.clone(),
    }
}

/// 기록이 비었을 때 적을 말. 기록 파일이 아예 없으면 세션 기록 저장이 꺼져 있을 수 있다고 알린다.
fn empty_note(file_exists: bool) -> &'static str {
    if file_exists {
        "agent.subagent.log_empty"
    } else {
        "agent.subagent.log_missing"
    }
}

fn term_rgb(c: gpui_cn::terminal::frame::Rgb) -> Rgba {
    rgb((u32::from(c.0) << 16) | (u32::from(c.1) << 8) | u32::from(c.2))
}

/// 터미널 16색에서 가져온 글 색.
struct Tone {
    text: Rgba,
    dim: Rgba,
    ok: Rgba,
    error: Rgba,
}

/// 진행 보기 한 줄. `mark`는 앞 칸의 기호(⏺·⎿·>)와 그 색이다.
struct Line {
    mark: Option<(&'static str, Rgba)>,
    /// 도구 결과처럼 한 칸 들여 쓴다.
    indent: bool,
    text: String,
    color: Rgba,
}

impl Line {
    fn plain(text: impl Into<String>, color: Rgba) -> Self {
        Self {
            mark: None,
            indent: false,
            text: text.into(),
            color,
        }
    }
}

/// Claude Code 화면처럼: 요청은 `>`, 답과 도구 호출은 `⏺`, 도구 결과는 `⎿` 아래 몇 줄.
fn entry_lines(entry: &Entry, tone: &Tone, out: &mut Vec<Line>) {
    match entry {
        Entry::Prompt(text) => out.push(Line {
            mark: Some((">", tone.dim)),
            indent: false,
            text: text.clone(),
            color: tone.dim,
        }),
        Entry::Text(text) => out.push(Line {
            mark: Some(("⏺", tone.text)),
            indent: false,
            text: text.clone(),
            color: tone.text,
        }),
        Entry::Tool { name, summary } => out.push(Line {
            mark: Some(("⏺", tone.ok)),
            indent: false,
            text: if summary.is_empty() {
                name.clone()
            } else {
                format!("{name}({summary})")
            },
            color: tone.text,
        }),
        Entry::Result {
            lines,
            more,
            failed,
        } => {
            let color = if *failed { tone.error } else { tone.dim };
            let mut text = if lines.is_empty() {
                tr("agent.subagent.empty_result").to_owned()
            } else {
                lines.join("\n")
            };
            if *more > 0 {
                text.push('\n');
                text.push_str(&tr_args("agent.subagent.more_lines", &[("n", more)]));
            }
            out.push(Line {
                mark: Some(("⎿", tone.dim)),
                indent: true,
                text,
                color,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        RECENT, State, Subagent, empty_note, follow_after_scroll, header_text, state_icon,
        sidebar_rows,
    };
    use super::super::test_ui;
    use crate::workspace::TabKind;
    use gpui_kit::{TestAppContext, px};
    use std::collections::HashSet;
    use std::time::{Duration, SystemTime};

    fn agent(id: &str, parent: Option<&str>, state: State) -> Subagent {
        Subagent {
            id: id.into(),
            name: id.into(),
            kind: "general-purpose".into(),
            state,
            started: SystemTime::UNIX_EPOCH,
            elapsed: Duration::ZERO,
            path: format!("/s/agent-{id}.jsonl").into(),
            pane: None,
            parent: parent.map(str::to_owned),
            depth: 1 + u32::from(parent.is_some()),
        }
    }

    #[test]
    fn sidebar_shows_running_and_viewed_with_indent() {
        let all = [
            agent("a", None, State::Running),
            agent("a1", Some("a"), State::Running),
            agent("a2", Some("a"), State::Done),
            agent("b", None, State::Done),
            agent("b1", Some("b"), State::Running),
        ];
        let none = HashSet::new();
        let now = SystemTime::now();
        let rows: Vec<(&str, usize)> = sidebar_rows(&all, &none, now)
            .into_iter()
            .map(|(a, i)| (a.id.as_str(), i))
            .collect();
        // 끝난 부모(b)가 빠지면 그 자식은 맨 왼쪽으로 온다.
        assert_eq!(rows, [("a", 0), ("a1", 1), ("b1", 0)]);
        // 기록 탭이 열린 것은 오래전에 끝났어도 남는다.
        let open = HashSet::from(["/s/agent-a2.jsonl".to_owned()]);
        let viewed = sidebar_rows(&all, &open, now);
        assert!(viewed.iter().any(|(a, i)| a.id == "a2" && *i == 1));
        // 끝난 지 5분 안이면 남고, 넘으면 빠진다.
        let mut fresh = agent("c", None, State::Done);
        fresh.started = now - Duration::from_secs(400);
        fresh.elapsed = Duration::from_secs(120);
        assert_eq!(
            sidebar_rows(std::slice::from_ref(&fresh), &none, now).len(),
            1
        );
        fresh.elapsed = Duration::from_secs(60);
        assert!(sidebar_rows(std::slice::from_ref(&fresh), &none, now).is_empty());
    }

    use super::super::test_ui::AppWindow;
    use super::Pane;
    use crate::agent_state::{Report, Session, State as Turn};

    /// The app with a lead, `N` teammates it started and a terminal of the user after them.
    fn open_team<const N: usize>(cx: &mut TestAppContext, repo: &test_ui::Repo) -> (AppWindow, usize, [usize; N], usize) {
        let app = test_ui::open_app(cx, &[&repo.work]);
        let lead = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        app.dispatch(cx, crate::shortcuts::NewTerminal);
        let other = app.read(cx, |a, _| a.active_tab_id()).expect("the new tab");
        app.dispatch(cx, crate::shortcuts::SelectTab(0));
        let mates = [(); N].map(|()| {
            let pane = app.command(cx, Some(lead), &["team", "split"]).expect("a teammate tab");
            let id: usize = pane.as_str().and_then(|p| p[1..].parse().ok()).expect("a pane id");
            app.command(cx, Some(lead), &["team", "title", &id.to_string(), "--name", &format!("mate-{id}")]).expect("named");
            app.started(cx, id);
            id
        });
        test_ui::settle(cx, app.window);
        (app, lead, mates, other)
    }

    /// The rows under a tab: name, depth, state.
    fn rows(app: &AppWindow, cx: &mut TestAppContext, tab: usize) -> Vec<(String, usize, State)> {
        app.read(cx, |a, cx| a.sidebar_agents(tab, cx).into_iter().map(|(a, i)| (a.name.clone(), i, a.state)).collect())
    }

    /// One poll that finds each teammate in a state: `Some(None)` rests, `None` tells nothing.
    fn poll(app: &AppWindow, cx: &mut TestAppContext, states: &[(usize, Option<Option<Turn>>)]) {
        let session = |state: &Option<Option<Turn>>| match state {
            Some(None) => Some(Session::Idle),
            Some(Some(_)) => Some(Session::Works),
            None => None,
        };
        let report = |state: &Option<Option<Turn>>| Report {
            state: state.clone(),
            hooked: true,
            session: session(state),
            ..Report::default()
        };
        let read = states.iter().map(|(tab, state)| (*tab, report(state), true, true, false)).collect();
        app.act(cx, move |a, _, cx| a.apply_agent_states(read, cx));
    }

    #[gpui_kit::test]
    fn teammates_are_rows_under_their_lead_and_not_tabs_of_their_own(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("sub-team-rows");
        let (app, lead, [one, two], other) = open_team(cx, &repo);
        let top = app.read(cx, |a, _| {
            let ws = &a.workspaces[0];
            ws.rows(None).into_iter().map(|t| ws.tabs[t].id).collect::<Vec<_>>()
        });
        assert_eq!(top, [lead, other]);
        assert_eq!(app.read(cx, |a, cx| a.sidebar_sizes(0, None, cx).len()), 2);
        // Claude Code also writes the teammate into its team file, as a tmux pane of the same number. The first
        // teammate has a subagent of its own.
        let mut twin = agent("twin", None, State::Running);
        twin.pane = Some(Pane { socket: None, id: format!("%{one}") });
        app.act(cx, move |a, _, _| {
            let helper = agent("helper", None, State::Running);
            a.sub.lists.insert(lead, (Default::default(), vec![twin, helper]));
            a.sub.lists.insert(one, (Default::default(), vec![agent("deep", None, State::Running)]));
        });
        let names = |rows: Vec<(String, usize, State)>| rows.into_iter().map(|(n, i, _)| (n, i)).collect::<Vec<_>>();
        let (first, second) = (format!("mate-{one}"), format!("mate-{two}"));
        let wanted = [(first, 0), ("deep".into(), 1), (second, 0), ("helper".into(), 0)];
        assert_eq!(names(rows(&app, cx, lead)), wanted, "each teammate once");
        // Folding hides rows only.
        assert_eq!(app.read(cx, |a, cx| a.subagent_row_count(lead, cx)), 5);
        app.act(cx, move |a, _, _| a.sub.folded.insert(lead));
        test_ui::settle(cx, app.window);
        assert_eq!(app.read(cx, |a, cx| a.subagent_row_count(lead, cx)), 1);
        assert!(app.read(cx, |a, _| [one, two].iter().all(|id| a.find_tab(*id).is_some())));
        assert!(!test_ui::shell_closed(one) && !test_ui::shell_closed(two));
        // Agents read whose teammate a tab is.
        let list = app.command(cx, Some(lead), &["tab", "list"]).expect("a list");
        let leads: Vec<_> = list.as_array().expect("rows").iter().map(|r| (r["id"].as_u64(), r["lead"].as_u64())).collect();
        let (id, by) = (|id: usize| Some(id as u64), Some(lead as u64));
        for row in [(id(lead), None), (id(other), None), (id(one), by), (id(two), by)] {
            assert!(leads.contains(&row), "{row:?} in {leads:?}");
        }
    }

    #[gpui_kit::test]
    fn the_keyboard_and_a_click_reach_a_teammate(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("sub-team-keys");
        let (app, lead, [one, two], other) = open_team(cx, &repo);
        let active = |app: &AppWindow, cx: &mut TestAppContext| app.read(cx, |a, _| a.active_tab_id()).expect("a tab");
        assert_eq!(active(&app, cx), lead, "the user's tab stays in view");
        // The panes of the teammates come after the tab `other`, the sidebar shows them before it.
        for next in [one, two, other, lead] {
            app.dispatch(cx, crate::shortcuts::NextTab);
            assert_eq!(active(&app, cx), next);
        }
        app.dispatch(cx, crate::shortcuts::SelectTab(2));
        assert_eq!(active(&app, cx), two);
        let before = app.read(cx, |a, _| a.workspaces[0].tabs.len());
        app.act(cx, move |a, window, cx| {
            let (mate, _) = a.sidebar_agents(lead, cx).swap_remove(0);
            let mate = mate.into_owned();
            a.open_subagent(0, &mate, window, cx);
        });
        assert_eq!(active(&app, cx), one, "its own tab");
        assert_eq!(app.read(cx, |a, _| a.workspaces[0].tabs.len()), before, "and no second one");
    }

    #[gpui_kit::test]
    fn dragging_keeps_a_team_together(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("sub-team-drag");
        let (app, lead, [mate], other) = open_team(cx, &repo);
        let pane = |app: &AppWindow, cx: &mut TestAppContext, id| app.read(cx, move |a, _| a.workspaces[0].layout.pane_of(id));
        let (own, beside) = (pane(&app, cx, lead), pane(&app, cx, mate));
        assert_ne!(own, beside);
        let dragged = |id, index| super::DraggedTab {
            id,
            workspace: 0,
            index,
            pane: 0,
            place: super::RenamePlace::Sidebar,
            label: "".into(),
        };
        // The lead goes below the user's tab, which is the second row, not the third tab.
        app.act(cx, move |a, _, cx| {
            let place = a.workspaces[0].place_in_section(lead, 1);
            a.move_tab(&dragged(lead, 0), 0, place, cx);
            a.adopt_pane(lead);
        });
        test_ui::settle(cx, app.window);
        let view = app.read(cx, |a, _| a.tabs_in_view().into_iter().map(|t| a.workspaces[0].tabs[t].id).collect::<Vec<_>>());
        assert_eq!(view, [other, lead, mate]);
        assert_eq!((pane(&app, cx, lead), pane(&app, cx, mate)), (own, beside), "no tab changed its pane");
        // A teammate's row drops onto a pane like a tab.
        app.act(cx, move |a, window, cx| {
            a.drop_on_pane(&dragged(mate, usize::MAX), own.expect("a pane"), None, window, cx);
        });
        assert_eq!(pane(&app, cx, mate), own);
        assert_eq!(rows(&app, cx, lead).len(), 1, "still under its lead");
    }

    #[gpui_kit::test]
    fn a_teammate_row_shows_whether_it_works_or_has_finished(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("sub-team-state");
        let (app, lead, [mate], _) = open_team(cx, &repo);
        let state = |app: &AppWindow, cx: &mut TestAppContext| rows(app, cx, lead)[0].2;
        let waits = Turn::Waiting { what: None, asks: true };
        assert_eq!(state(&app, cx), State::Unknown);
        for (read, wanted) in [
            (Some(None), State::Unknown),
            (Some(Some(Turn::Busy)), State::Running),
            (Some(Some(waits)), State::Waiting),
            (Some(None), State::Done),
        ] {
            poll(&app, cx, &[(mate, read)]);
            assert_eq!(state(&app, cx), wanted);
        }
        assert!(app.read(cx, |a, _| a.agent_done.is_empty()), "its row says so; it is no news for the user");
        // It stopped on an error.
        let error = Report { state: Some(None), exact: true, failed: true, ..Report::default() };
        app.act(cx, move |a, _, cx| a.apply_agent_states(vec![(mate, error, true, true, false)], cx));
        assert_eq!(state(&app, cx), State::Failed);
        assert!(app.read(cx, |a, _| a.finished_teammates(lead).is_empty()));
        // A folded list still tells that a teammate waits, and of its notifications.
        let folded = |app: &AppWindow, cx: &mut TestAppContext| {
            app.read(cx, |a, cx| a.folded_team(&a.sidebar_agents(lead, cx), &HashSet::new()))
        };
        assert_eq!(folded(&app, cx), (false, 0));
        poll(&app, cx, &[(mate, Some(Some(Turn::Waiting { what: None, asks: true })))]);
        // In one step: the next frame marks it read, because a pane shows the teammate.
        let (waits, unread) = app.act(cx, move |a, _, cx| {
            a.push_alert(Some(crate::notify::Target::Tab(mate)), "asks".into(), "a".into(), false);
            a.folded_team(&a.sidebar_agents(lead, cx), &HashSet::new())
        });
        assert!(waits && unread > 0);
        poll(&app, cx, &[(mate, Some(None))]);
        // Its own subagent still works.
        app.act(cx, move |a, _, _| {
            a.sub.lists.insert(mate, (Default::default(), vec![agent("deep", None, State::Running)]))
        });
        assert_eq!(state(&app, cx), State::Running);
    }

    /// The session went to the background from tab 1 and is attached in tab 2.
    #[test]
    fn a_session_that_moved_to_another_tab_is_listed_once() {
        let mut sub = super::Subagents::default();
        for (tab, session) in [(1, "/s/one.jsonl"), (2, "/s/one.jsonl"), (3, "/s/ended.jsonl")] {
            sub.lists.insert(tab, (session.into(), vec![agent("a", None, State::Running)]));
        }
        assert!(!sub.drop_moved(), "nobody runs it now");
        sub.leaders.insert(2, SystemTime::now());
        assert!(sub.drop_moved() && !sub.drop_moved());
        let mut left: Vec<_> = sub.lists.into_keys().collect();
        left.sort_unstable();
        assert_eq!(left, [2, 3]);
    }

    /// A teammate inside the lead's process goes on after the lead's turn; quitting would end it.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn quitting_asks_while_a_subagent_works_after_the_turn(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("sub-quit");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        app.started(cx, tab);
        test_ui::shell_runs(tab, Some((std::process::id(), "claude")));
        test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, cx| !a.agent_tabs(cx).is_empty()));
        let set = |app: &AppWindow, cx: &mut TestAppContext, state| {
            app.act(cx, move |a, _, _| {
                a.agent_states.clear();
                a.sub.lists.insert(tab, (Default::default(), vec![agent("mate", None, state)]));
            });
            app.read(cx, |a, cx| a.exit_work(cx))
        };
        assert_eq!(set(&app, cx, State::Running), [tab]);
        assert!(set(&app, cx, State::Done).is_empty());
    }

    #[gpui_kit::test]
    fn close_finished_closes_no_teammate_that_works(cx: &mut TestAppContext) {
        let Some(_home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::close_finished_closes_no_teammate_that_works"
        )) else {
            return;
        };
        let repo = test_ui::Repo::new("sub-team-close");
        let (app, lead, [done, called, shell, new], other) = open_team(cx, &repo);
        let dir = crate::sessions::statusline_dir().expect("a home");
        let sessions = crate::sessions::claude_dir(&crate::sessions::home_dir().expect("a home")).join("sessions");
        // What Claude Code (`file`) and its hooks (`state`) say when they are read again.
        let say = |tab: usize, state: &str, file: Option<&str>| {
            let record = serde_json::json!({"state": state, "pids": [9000 + tab], "at": 1});
            crate::agent_state::write_private(&dir, &format!("s{tab}.state"), record.to_string().as_bytes());
            let info = serde_json::json!({"pid": 9000 + tab, "status": file});
            crate::agent_state::write_private(&sessions, &format!("{}.json", 9000 + tab), info.to_string().as_bytes());
        };
        for tab in [done, called, shell, new] {
            test_ui::shell_runs(tab, Some((9000 + tab as u32, "claude")));
            test_ui::wait_until(cx, app.window, |cx| {
                app.read(cx, |a, cx| a.agent_tabs(cx).iter().any(|agent| agent.0 == tab))
            });
            app.act(cx, move |a, _, _| a.tab_mut(tab).expect("open").busy = true);
        }
        let (busy, idle) = (|| Some(Some(Turn::Busy)), || Some(None));
        poll(&app, cx, &[(done, busy()), (called, busy()), (shell, busy()), (new, idle())]);
        poll(&app, cx, &[(done, idle()), (called, idle()), (shell, idle()), (new, idle())]);
        let mut finished = app.read(cx, |a, _| a.finished_teammates(lead));
        finished.sort_unstable();
        assert_eq!(finished, [done, called, shell]);
        // Since that poll `called` got new instructions, which its hooks do not tell yet, and the turn of `shell`
        // was stopped with Esc while its background shell runs on.
        say(done, "idle", Some("idle"));
        say(called, "idle", Some("busy"));
        say(shell, "idle", Some("shell"));
        say(new, "idle", Some("idle"));
        let left = |app: &AppWindow, cx: &mut TestAppContext| {
            let mut ids = app.read(cx, |a, _| a.workspaces[0].tabs.iter().map(|tab| tab.id).collect::<Vec<_>>());
            ids.sort_unstable();
            ids
        };
        let close = |cx: &mut TestAppContext| {
            let rx = app.command_later(cx, Some(lead), &["tab", "close-finished", "self"]);
            test_ui::settle(cx, app.window);
            rx.try_recv().expect("answered").expect("ran")["closed"].clone()
        };
        let prints = |tabs: &[usize], output| tabs.iter().for_each(|tab| crate::term_activity::set_output(*tab, output));
        // Nothing vouches for `done`, or its terminal still prints.
        prints(&[done, called, shell, new], None);
        say(done, "idle", None);
        assert_eq!(close(cx), serde_json::json!([]));
        say(done, "idle", Some("idle"));
        // Later than now, so that a slow machine does not make it old.
        prints(&[done], Some(std::time::Instant::now() + std::time::Duration::from_secs(600)));
        assert_eq!(close(cx), serde_json::json!([]));
        prints(&[done], None);
        let target = lead.to_string();
        let refused = app.command(cx, Some(other), &["tab", "close-finished", &target]);
        assert!(refused.is_err(), "another agent's teammates: {refused:?}");
        assert_eq!(close(cx), serde_json::json!([done]));
        let mut wanted = vec![lead, called, shell, new, other];
        wanted.sort_unstable();
        assert_eq!(left(&app, cx), wanted);
        // The button of the list does the same, and asks nothing though Claude Code still runs.
        say(called, "idle", Some("idle"));
        app.act(cx, move |a, window, cx| {
            a.close_finished_teammates(lead, None, window, cx);
        });
        test_ui::settle(cx, app.window);
        wanted.retain(|id| *id != called);
        assert_eq!(left(&app, cx), wanted);
        assert!(app.read(cx, |a, _| a.close_prompt.is_none()));
    }

    /// The tab list goes by panes, so the teammate above the user's tab in the sidebar comes after it there.
    #[gpui_kit::test]
    fn close_to_the_right_goes_by_the_order_on_screen(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("sub-team-right");
        let (app, lead, [one, two], other) = open_team(cx, &repo);
        let labels = |app: &AppWindow, cx: &mut TestAppContext, id: usize, place| {
            app.read(cx, move |a, cx| {
                let (w, t) = a.find_tab(id).expect("open");
                let entries = a.tab_menu(w, t, place, cx).into_iter();
                let labels = entries.filter_map(|e| match e {
                    crate::menu::Entry::Item { label, .. } => Some(label.to_string()),
                    crate::menu::Entry::Separator => None,
                });
                labels.collect::<Vec<_>>()
            })
        };
        let close_right = crate::i18n::tr("app.tab.close_right").to_owned();
        assert!(!labels(&app, cx, other, super::RenamePlace::Sidebar).contains(&close_right), "the last row");
        app.act(cx, move |a, window, cx| {
            let (w, t) = a.find_tab(one).expect("open");
            let entries = a.tab_menu(w, t, super::RenamePlace::Sidebar, cx);
            let run = entries.into_iter().find_map(|e| match e {
                crate::menu::Entry::Item { label, run, .. } if label == close_right => Some(run),
                _ => None,
            });
            run.expect("the entry")(a, window, cx);
        });
        test_ui::settle(cx, app.window);
        let left = app.read(cx, |a, _| a.workspaces[0].tabs.iter().map(|tab| tab.id).collect::<Vec<_>>());
        assert_eq!(left, [lead, one], "the rows below it, {two} and {other}");
    }

    #[gpui_kit::test]
    fn a_subagent_opens_in_the_sub_workspace_of_its_agent(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("sub-subagent");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let leader = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let id = leader.to_string();
        for args in [
            &["workspace", "sub", "new", "web"][..],
            &["tab", "move", &id, "--sub", "web"],
            // The user looks at another tab when they click the subagent's row.
            &["tab", "new", "terminal", "--new", "--no-sub", "--focus"],
        ] {
            app.command(cx, Some(leader), args).unwrap_or_else(|e| panic!("{args:?}: {e}"));
        }
        app.act(cx, |a, window, cx| {
            let helper = agent("helper", None, State::Running);
            a.sub.lists.insert(leader, (Default::default(), vec![helper.clone()]));
            a.open_subagent(0, &helper, window, cx);
        });
        let subs = app.read(cx, |a, _| {
            let views = a.workspaces[0].tabs.iter().filter(|tab| tab.kind == TabKind::Subagent);
            views.map(|tab| tab.sub.clone()).collect::<Vec<_>>()
        });
        assert_eq!(subs, [Some("web".to_owned())]);
        assert_eq!(app.read(cx, |a, _| a.current_sub(0).map(str::to_owned)).as_deref(), Some("web"), "it is in view");
    }

    /// 실제 Claude Code 기록 꼴: 도는 동안 설명 파일에 `finished`가 없고, 기록은 자라거나
    /// (따로 떼어 낸 작업 폴더에서 뒤에서 도는 것은) 아직 없다. 끝나면 `finished: true`가 붙고 5분 뒤 사이드바에서 빠진다.
    #[test]
    fn running_claude_subagent_shows_until_finished() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("cozzle-sidebar-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let session = dir.join("s1.jsonl");
        let subs = dir.join("s1").join("subagents");
        fs::create_dir_all(&subs).unwrap();
        fs::write(&session, "").unwrap();
        // The parent's turn is active, so the foreground one counts as working too.
        let leader = Some(crate::subagents::Leader {
            start: SystemTime::now() - Duration::from_secs(60),
            turn: true,
        });
        let fg = r#"{"agentType":"Explore","description":"버그 찾기","toolUseId":"t1","spawnDepth":1,"requestShape":"foreground"}"#;
        fs::write(subs.join("agent-a1.meta.json"), fg).unwrap();
        fs::write(subs.join("agent-a1.jsonl"), "{\"type\":\"user\"}\n").unwrap();
        let bg = r#"{"agentType":"general-purpose","description":"사이드바 고치기","worktreePath":"/tmp/wt/agent-a2","spawnedWithWorktree":true,"spawnDepth":1,"requestShape":"background"}"#;
        fs::write(subs.join("agent-a2.meta.json"), bg).unwrap();
        let child = r#"{"agentType":"general-purpose","description":"하위 일","parentAgentId":"a2","spawnDepth":2,"requestShape":"background"}"#;
        fs::write(subs.join("agent-a3.meta.json"), child).unwrap();
        // 끝난 지 5분이 지난 때로 본다.
        let later = SystemTime::now() + RECENT + Duration::from_secs(1);
        let names = |agents: &[Subagent]| -> Vec<(String, usize)> {
            sidebar_rows(agents, &HashSet::new(), later)
                .into_iter()
                .map(|(a, i)| (a.name.clone(), i))
                .collect()
        };
        let running = crate::subagents::list(&session, leader);
        assert!(running.iter().all(|a| a.state == State::Running));
        assert_eq!(
            names(&running),
            [
                ("버그 찾기".to_owned(), 0),
                ("사이드바 고치기".to_owned(), 0),
                ("하위 일".to_owned(), 1)
            ]
        );
        // 기록이 자라도 같은 줄이다.
        let log = subs.join("agent-a1.jsonl");
        fs::write(&log, "{\"type\":\"user\"}\n{\"type\":\"assistant\"}\n").unwrap();
        assert_eq!(crate::subagents::list(&session, leader).len(), 3);
        // 끝나면 Claude Code가 설명 파일에 `finished`를 붙인다.
        let done = |path: &str, text: &str| {
            let text = text.trim_end_matches('}').to_owned() + r#","finished":true}"#;
            fs::write(subs.join(path), text).unwrap();
        };
        done("agent-a1.meta.json", fg);
        done("agent-a3.meta.json", child);
        let after = crate::subagents::list(&session, leader);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(names(&after), [("사이드바 고치기".to_owned(), 0)]);
    }

    #[test]
    fn every_state_has_its_own_icon() {
        // The icon is the only mark of a row's state, so no two states share one.
        let icons: HashSet<&str> = [
            State::Running,
            State::Waiting,
            State::Done,
            State::Failed,
            State::Cancelled,
            State::Unknown,
        ]
        .map(state_icon)
        .into();
        assert_eq!(icons.len(), 6);
        assert_eq!(state_icon(State::Running), super::SPINNER);
        assert_eq!(state_icon(State::Done), "check");
    }

    #[test]
    fn rows_say_their_state() {
        let running = agent("a", None, State::Running);
        // Every state reads differently (in the row tooltip and `cozzle agents`).
        let titles: HashSet<&str> = [
            State::Running,
            State::Waiting,
            State::Done,
            State::Failed,
            State::Cancelled,
            State::Unknown,
        ]
        .map(State::title)
        .into();
        assert_eq!(titles.len(), 6);
        // The header counts the running ones only when there are any.
        let done = agent("b", None, State::Done);
        assert_ne!(
            header_text(&[(&running, 0), (&done, 0)]),
            header_text(&[(&done, 0), (&done, 0)])
        );
        // An unknown row leaves the list like a finished one, 5 minutes after its last record.
        let mut unknown = agent("u", None, State::Unknown);
        let now = SystemTime::now();
        unknown.started = now - Duration::from_secs(1000);
        unknown.elapsed = Duration::from_secs(900);
        let none = HashSet::new();
        assert_eq!(
            sidebar_rows(std::slice::from_ref(&unknown), &none, now).len(),
            1
        );
        unknown.elapsed = Duration::from_secs(60);
        assert!(sidebar_rows(std::slice::from_ref(&unknown), &none, now).is_empty());
    }

    #[test]
    fn follows_until_scrolled_up() {
        let (bottom, max) = (px(-500.), px(500.));
        assert!(!follow_after_scroll(bottom, max, px(40.)));
        assert!(!follow_after_scroll(px(-200.), max, px(-100.)));
        assert!(follow_after_scroll(px(-460.), max, px(-40.)));
        assert!(follow_after_scroll(bottom, max, px(-40.)));
    }

    #[test]
    fn missing_log_file_says_so() {
        assert_eq!(empty_note(true), "agent.subagent.log_empty");
        assert_eq!(empty_note(false), "agent.subagent.log_missing");
    }
}

#[cfg(test)]
mod ui_tests {
    use std::path::{Path, PathBuf};

    use gpui_kit::TestAppContext;

    use super::super::test_ui::{self, AppWindow};
    use crate::i18n::tr;
    use crate::subagents::{self, Entry};

    /// A Claude Code session under the test home with one finished subagent; returns
    /// (session record, subagent record).
    fn session(home: &Path) -> (PathBuf, PathBuf) {
        let project = home.join(".claude/projects/-work");
        let subs = project.join("s1/subagents");
        std::fs::create_dir_all(&subs).expect("test home is writable");
        let session = project.join("s1.jsonl");
        std::fs::write(&session, "").expect("test home is writable");
        let record = subs.join("agent-a1.jsonl");
        let lines = [
            r#"{"type":"user","message":{"content":"find the login bug"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"cargo test"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"fixed it"}]}}"#,
        ];
        std::fs::write(&record, lines.join("\n")).expect("test home is writable");
        std::fs::write(
            subs.join("agent-a1.meta.json"),
            r#"{"agentType":"Explore","description":"Login bug","finished":true}"#,
        )
        .expect("test home is writable");
        (session, record)
    }

    /// The window with the session listed under its first tab, as the watcher would list it.
    fn open(cx: &mut TestAppContext, home: &Path) -> (AppWindow, usize, PathBuf) {
        let (session, record) = session(home);
        let app = test_ui::open_app(cx, &[home]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let agents = subagents::list(&session, None);
        assert_eq!(agents.len(), 1, "the fixture lists one subagent");
        app.act(cx, move |a, _, cx| {
            a.apply_subagents(Some(vec![(tab, Some((session, agents)), None)]), Vec::new(), cx)
        });
        (app, tab, record)
    }

    fn menu_label(app: &AppWindow, cx: &mut TestAppContext, tab: usize) -> String {
        app.read(cx, |a, _| {
            let agent = a.sub.lists[&tab].1[0].clone();
            match a.subagent_menu(0, &agent).remove(0) {
                crate::menu::Entry::Item { label, .. } => label.to_string(),
                crate::menu::Entry::Separator => String::new(),
            }
        })
    }

    fn run_menu(app: &AppWindow, cx: &mut TestAppContext, tab: usize) {
        app.act(cx, move |a, window, cx| {
            let agent = a.sub.lists[&tab].1[0].clone();
            if let crate::menu::Entry::Item { run, .. } = a.subagent_menu(0, &agent).remove(0) {
                run(a, window, cx);
            }
        });
    }

    #[gpui_kit::test]
    fn a_listed_subagent_gets_a_row_under_its_tab(cx: &mut TestAppContext) {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::a_listed_subagent_gets_a_row_under_its_tab"
        )) else {
            return;
        };
        let (app, tab, _) = open(cx, &home);
        assert_eq!(app.read(cx, |a, cx| a.subagent_row_count(tab, cx)), 2, "a heading and the agent");
        app.act(cx, move |a, _, _| {
            a.sub.folded.insert(tab);
        });
        assert_eq!(app.read(cx, |a, cx| a.subagent_row_count(tab, cx)), 1, "folded keeps the heading");
    }

    #[gpui_kit::test]
    fn view_log_opens_the_record_and_close_log_closes_it(cx: &mut TestAppContext) {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::view_log_opens_the_record_and_close_log_closes_it"
        )) else {
            return;
        };
        let (app, tab, record) = open(cx, &home);
        assert_eq!(menu_label(&app, cx, tab), tr("agent.subagent.view_log"));
        run_menu(&app, cx, tab);
        let (kind, file, id) = app.read(cx, |a, _| {
            let t = &a.workspaces[0].tabs[a.active_tab];
            (t.kind, t.file.clone(), t.id)
        });
        assert!(kind == super::TabKind::Subagent);
        assert_eq!(file.as_deref(), Some(record.as_path()));
        let entries = app.read(cx, move |a, _| a.sub.logs.get(&id).map(|l| l.entries.clone()));
        assert_eq!(
            entries.expect("the shown log was read").first(),
            Some(&Entry::Prompt("find the login bug".into()))
        );
        assert_eq!(menu_label(&app, cx, tab), tr("agent.subagent.close_log"));
        run_menu(&app, cx, tab);
        assert!(app.read(cx, move |a, _| a.find_tab(id).is_none()));
    }

    #[gpui_kit::test]
    fn agents_json_lists_the_known_session(cx: &mut TestAppContext) {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::agents_json_lists_the_known_session"
        )) else {
            return;
        };
        let (app, _, _) = open(cx, &home);
        let value = app.read(cx, |a, cx| a.subagents_json(0, 0, cx)());
        assert_eq!(value[0]["name"], "Login bug", "{value}");
        assert_eq!(value[0]["kind"], "Explore", "{value}");
    }

    #[gpui_kit::test]
    fn closing_the_leader_tab_forgets_its_list(cx: &mut TestAppContext) {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::closing_the_leader_tab_forgets_its_list"
        )) else {
            return;
        };
        let (app, tab, _) = open(cx, &home);
        app.dispatch(cx, crate::shortcuts::NewTerminal);
        app.dispatch(cx, crate::shortcuts::SelectTab(0));
        app.dispatch(cx, crate::shortcuts::CloseTab);
        app.act(cx, |a, _, cx| a.apply_subagents(None, Vec::new(), cx));
        assert!(app.read(cx, move |a, _| !a.sub.lists.contains_key(&tab)));
    }

    /// Opens the log of the fixture's subagent and returns the log tab's id.
    fn view_log(app: &AppWindow, cx: &mut TestAppContext, tab: usize) -> usize {
        run_menu(app, cx, tab);
        app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].id)
    }

    fn entries(app: &AppWindow, cx: &mut TestAppContext, id: usize) -> Vec<Entry> {
        app.read(cx, move |a, _| a.sub.logs.get(&id).map(|l| l.entries.clone()).unwrap_or_default())
    }

    #[gpui_kit::test]
    fn the_watcher_rereads_a_growing_log_and_drops_a_list_that_empties(cx: &mut TestAppContext) {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::the_watcher_rereads_a_growing_log_and_drops_a_list_that_empties"
        )) else {
            return;
        };
        let (app, tab, record) = open(cx, &home);
        // Still running: no `finished` in the description file, so the shown log keeps being read.
        let meta = record.with_file_name("agent-a1.meta.json");
        std::fs::write(&meta, r#"{"agentType":"Explore","description":"Login bug"}"#).expect("writable");
        let session = home.join(".claude/projects/-work/s1.jsonl");
        let agents = subagents::list(&session, None);
        app.act(cx, move |a, _, cx| {
            a.apply_subagents(Some(vec![(tab, Some((session, agents)), None)]), Vec::new(), cx)
        });
        let id = view_log(&app, cx, tab);
        assert_eq!(entries(&app, cx, id).len(), 3);
        let mut text = std::fs::read_to_string(&record).expect("fixture exists");
        text.push_str("\n{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"second pass\"}]}}");
        std::fs::write(&record, text).expect("writable");
        app.act(cx, |_, _, cx| super::CozzleApp::watch_subagents(cx));
        assert_eq!(entries(&app, cx, id).last(), Some(&Entry::Text("second pass".into())));
        // The list is read again every few ticks; once the session has no subagents it goes.
        std::fs::remove_dir_all(record.parent().expect("subagents folder")).expect("removable");
        for _ in 0..super::LIST_EVERY {
            cx.executor().advance_clock(super::LIVE);
            test_ui::settle(cx, app.window);
        }
        assert!(app.read(cx, move |a, _| !a.sub.lists.contains_key(&tab)));
    }

    /// The log follows its end, so any extra scroll range hides the first line under the header.
    #[gpui_kit::test]
    fn a_log_that_fits_does_not_scroll(cx: &mut TestAppContext) {
        let Some(home) =
            crate::test_home::isolated(concat!(module_path!(), "::a_log_that_fits_does_not_scroll"))
        else {
            return;
        };
        let (app, tab, _) = open(cx, &home);
        let id = view_log(&app, cx, tab);
        test_ui::settle(cx, app.window);
        let (height, range) = app.read(cx, move |a, _| {
            let scroll = &a.sub.logs.get(&id).expect("the log tab is open").scroll;
            (scroll.bounds().size.height, scroll.max_offset().y)
        });
        assert!(height > gpui_kit::px(0.), "the log is drawn");
        assert_eq!(range, gpui_kit::px(0.));
    }

    #[gpui_kit::test]
    fn scrolling_the_log_up_stops_following_until_jump_to_bottom(cx: &mut TestAppContext) {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::scrolling_the_log_up_stops_following_until_jump_to_bottom"
        )) else {
            return;
        };
        use gpui_kit::AppContext as _;
        let (app, tab, _) = open(cx, &home);
        let id = view_log(&app, cx, tab);
        let following = |app: &AppWindow, cx: &mut TestAppContext| {
            app.read(cx, move |a, _| a.sub.logs.get(&id).map(|l| l.follow))
        };
        assert_eq!(following(&app, cx), Some(true));
        // A wheel turn up over the log, which fills the middle of the window.
        cx.update_window(app.window, |_, window, cx| {
            use gpui_kit::InputEvent as _;
            let event = gpui_kit::ScrollEvent {
                position: gpui_kit::point(gpui_kit::px(700.), gpui_kit::px(400.)),
                delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(40.))),
                ..Default::default()
            };
            window.dispatch_event(event.to_platform_input(), cx);
        })
        .expect("window is open");
        test_ui::settle(cx, app.window);
        assert_eq!(following(&app, cx), Some(false));
        app.act(cx, move |a, _, _| a.jump_to_bottom(id));
        assert_eq!(following(&app, cx), Some(true));
    }
}
