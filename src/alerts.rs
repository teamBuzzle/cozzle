//! 알림 목록과 알림을 눌렀을 때 갈 곳. 앱 안 목록과 운영체제 알림이 같은 길로 간다.

use super::*;
use crate::notify::Target;
use crate::settings::NotifyKind;

/// 알림이 가리키는 곳을 지금 열린 화면에서 찾은 결과.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Jump {
    /// (워크스페이스, 탭 자리)
    Tab(usize, usize),
    /// 워크스페이스로 가서 이 패널을 연다.
    Workspace(usize, Option<Panel>),
    Update,
    ServerFiles,
}

/// 경로가 든 워크스페이스. 겹쳐 연 워크스페이스면 가장 깊은 쪽이다.
fn workspace_of(path: &Path, workspaces: &[Workspace]) -> Option<usize> {
    workspaces
        .iter()
        .enumerate()
        .filter(|(_, ws)| path.starts_with(&ws.root))
        .max_by_key(|(_, ws)| ws.root.components().count())
        .map(|(w, _)| w)
}

/// 알림이 갈 곳을 찾는다. 탭이 닫혔거나 워크스페이스를 닫아 갈 곳이 없으면 `None`이다.
/// 탭 번호는 저장 세션에 남으므로 지난 실행의 알림도 같은 탭으로 간다.
pub(super) fn resolve(target: &Target, workspaces: &[Workspace]) -> Option<Jump> {
    let tab_where = |hit: &dyn Fn(&crate::workspace::Tab) -> bool| {
        workspaces
            .iter()
            .enumerate()
            .find_map(|(w, ws)| ws.tabs.iter().position(hit).map(|t| Jump::Tab(w, t)))
    };
    match target {
        Target::Tab(id) => tab_where(&|t| t.id == *id),
        Target::File(path) => {
            tab_where(&|t| t.file.as_deref() == Some(path.as_path())).or_else(|| {
                workspace_of(path, workspaces).map(|w| Jump::Workspace(w, Some(Panel::Files)))
            })
        }
        Target::Workspace(root) => workspace_of(root, workspaces).map(|w| Jump::Workspace(w, None)),
        Target::Git(repo) => {
            let w = workspace_of(repo, workspaces)?;
            // 그래프 탭은 고른 저장소, 없으면 탭 폴더가 든 저장소를 보인다.
            let graph = workspaces[w].tabs.iter().position(|t| {
                t.kind == TabKind::Graph && t.repo.as_deref().unwrap_or(&t.cwd).starts_with(repo)
            });
            Some(
                graph.map_or(Jump::Workspace(w, Some(Panel::SourceControl)), |t| {
                    Jump::Tab(w, t)
                }),
            )
        }
        Target::Settings(root) | Target::Logins(root) => {
            workspace_of(root, workspaces).map(|w| Jump::Workspace(w, Some(Panel::Settings)))
        }
        Target::Update => Some(Jump::Update),
        // A login that is gone says so (`go_to`).
        Target::ServerFiles(_) => Some(Jump::ServerFiles),
        // Opens outside the window (`go_to`).
        Target::Reveal(_) => None,
    }
}

/// The root of the workspace a click on the alert goes to now, for grouping system notifications.
fn group_root<'a>(target: &Target, workspaces: &'a [Workspace]) -> Option<&'a Path> {
    match resolve(target, workspaces)? {
        Jump::Tab(w, _) | Jump::Workspace(w, _) => Some(&workspaces[w].root),
        Jump::Update | Jump::ServerFiles => None,
    }
}

impl CozzleApp {
    pub(super) fn alert(
        &mut self,
        title: impl Into<String>,
        body: impl Into<String>,
        failed: bool,
    ) {
        self.alert_at(None, title, body, failed);
    }

    /// Source tab name for alert titles, as the tab strip shows it (without the unsaved dot).
    pub(super) fn alert_source(&self, id: usize, cx: &App) -> String {
        source_name(&self.workspaces, id, |t| {
            tab_name(t).unwrap_or_else(|| auto_label(t, cx).to_string())
        })
    }

    /// 알림을 남기고 운영체제 알림으로도 띄운다. `target`은 누르면 갈 곳이다.
    pub(crate) fn alert_at(
        &mut self,
        target: Option<Target>,
        title: impl Into<String>,
        body: impl Into<String>,
        failed: bool,
    ) {
        let kind = if failed { NotifyKind::Failed } else { NotifyKind::Other };
        self.alert_full(target, title.into(), body.into(), failed, None, kind);
    }

    /// `alert_at`에 권한 요청 번호(`ask`)를 더한 것. 있으면 운영체제 알림에 허용·거부 단추를 단다.
    /// `kind` picks the Settings switch that decides whether the system notification shows.
    pub(super) fn alert_full(
        &mut self,
        target: Option<Target>,
        title: String,
        body: String,
        failed: bool,
        ask: Option<u64>,
        kind: NotifyKind,
    ) {
        if let Some(Target::Tab(id)) = &target {
            self.tab_alerts.insert(*id, std::time::Instant::now());
        }
        // 창이 앞에 있고 그 탭이 어느 칸이든 보이면 이미 보고 있다. 울리지 않고 읽음으로만 남긴다.
        let seen = seen(target.as_ref(), self.window_active, |id| self.tab_shown(id));
        if self.settings.notifies(kind) && !seen {
            let sound = self.settings.notification_sound;
            let root = target.as_ref().and_then(|t| group_root(t, &self.workspaces));
            let thread =
                crate::notify::thread(self.settings.notification_grouping, target.as_ref(), root);
            crate::notify::send(&title, &body, self.alert_seq, target.as_ref(), ask, sound, &thread);
        }
        self.push_alert(target, title, body, failed);
        if let Some(alert) = self.alerts.first_mut() {
            alert.ask = ask;
        }
        if seen && let Some(alert) = self.alerts.first_mut() {
            alert.read = true;
        }
    }

    /// 창이 앞에 있는 동안 화면에 보이는 탭의 알림을 읽음으로 칠한다. 그 화면을 봤으면 읽은 것이다.
    pub(super) fn mark_seen_alerts(&mut self) -> bool {
        if !self.window_active {
            return false;
        }
        let mut changed = false;
        for i in 0..self.alerts.len() {
            if !self.alerts[i].read
                && let Some(Target::Tab(id)) = self.alerts[i].target
                && self.tab_shown(id)
            {
                self.alerts[i].read = true;
                changed = true;
            }
        }
        changed
    }

    /// 그 탭을 가리키는 읽지 않은 알림 수. 탭 줄·왼쪽 목록의 배지가 쓴다.
    pub(super) fn tab_unread(&self, id: usize) -> usize {
        self.alerts
            .iter()
            .filter(|a| !a.read && a.target == Some(Target::Tab(id)))
            .count()
    }

    /// 앱 안 알림 목록에만 남긴다.
    pub(super) fn push_alert(
        &mut self,
        target: Option<Target>,
        title: String,
        body: String,
        failed: bool,
    ) {
        self.alerts.insert(
            0,
            Alert {
                id: self.alert_seq,
                title,
                body,
                failed,
                at: std::time::SystemTime::now(),
                target,
                // 목록이 열려 있어도 읽지 않음으로 둔다. 읽음은 누르거나 보거나 "모두 읽음"으로 바꾼다.
                read: false,
                ask: None,
                wait: false,
                by_mode: false,
            },
        );
        self.alert_seq += 1;
        self.alerts.truncate(MAX_ALERTS);
    }

    /// 알림이 가리키는 곳으로 간다. 갈 곳이 없어졌으면 아무것도 바꾸지 않는다.
    pub(super) fn go_to(&mut self, target: &Target, window: &mut Window, cx: &mut Context<Self>) {
        if let Target::Reveal(path) = target {
            cx.reveal_path(path);
            return;
        }
        if let Target::ServerFiles(dest) = target {
            return self.open_server_files(dest, window, cx);
        }
        match resolve(target, &self.workspaces) {
            Some(Jump::Tab(w, t)) => {
                self.unfold_to(w, t);
                self.select_tab(w, t);
                self.show_asks(self.workspaces[w].tabs[t].id);
                // 나눠 보는 중이면 그 탭이 든 칸을 보이고 그 칸으로 옮긴다.
                self.sync_split();
                self.focus_active(window, cx);
            }
            Some(Jump::Workspace(w, panel)) => {
                if matches!(target, Target::Logins(_)) {
                    self.settings_tab = SettingsTab::Browser;
                }
                if w != self.active_workspace {
                    self.show_workspace(w);
                    self.focus_active(window, cx);
                }
                self.workspaces[w].open = true;
                if let Some(panel) = panel {
                    self.jump_panel(panel, cx);
                }
            }
            Some(Jump::Update) => self.updater.update(cx, |u, cx| u.reveal(cx)),
            Some(Jump::ServerFiles) | None => {}
        }
        cx.notify();
    }

    /// 운영체제 알림을 눌렀다. 이번 실행의 알림이면 읽음으로 칠한다.
    pub(super) fn open_click(
        &mut self,
        click: crate::notify::Click,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(alert) = click
            .alert
            .and_then(|id| self.alerts.iter_mut().find(|a| a.id == id))
        {
            alert.read = true;
        }
        if let Some(target) = &click.target {
            self.go_to(target, window, cx);
        }
    }

    /// 읽지 않은 알림 수. 벨 버튼 점과 "모두 읽음" 단추가 쓴다.
    pub(super) fn unread_count(&self) -> usize {
        unread(&self.alerts)
    }

    /// 목록에서 누른 알림 하나를 읽음으로 칠한다.
    pub(super) fn mark_alert_read(&mut self, id: u64) {
        if let Some(alert) = self.alerts.iter_mut().find(|a| a.id == id) {
            alert.read = true;
        }
    }

    /// Marks what the list shows as read.
    pub(super) fn mark_alerts_read(&mut self) {
        let shown: Vec<u64> = self.shown_alerts().map(|alert| alert.id).collect();
        for alert in self.alerts.iter_mut().filter(|alert| shown.contains(&alert.id)) {
            alert.read = true;
        }
    }
}

impl CozzleApp {
    /// 인박스: 모든 워크스페이스에서 답을 기다리는 탭(오래 기다린 순), 보지 않은 끝난 차례.
    /// 알림 패널 맨 위에 둔다.
    pub(super) fn inbox(&self) -> Vec<(usize, &'static str)> {
        let mut waiting: Vec<(usize, std::time::Instant)> = self
            .agent_states
            .iter()
            .filter(|(_, t)| {
                matches!(t.state, crate::agent_state::State::Waiting { asks: true, .. })
            })
            .map(|(id, t)| (*id, t.since()))
            .collect();
        waiting.sort_by_key(|(_, since)| *since);
        // 앱이 답할 수 있는 요청이 먼저, 그다음 터미널로만 답할 수 있는 기다림.
        let mut items = self.inbox_asks();
        let rest: Vec<(usize, &'static str)> = waiting
            .into_iter()
            .filter(|(id, _)| !items.iter().any(|(t, _)| t == id))
            .map(|(id, _)| (id, tr("agent.state.waiting")))
            .collect();
        items.extend(rest);
        let tabs = self.workspaces.iter().flat_map(|ws| &ws.tabs);
        items.extend(
            tabs.filter(|t| self.agent_done.contains(&t.id))
                .map(|t| (t.id, tr("agent.state.done"))),
        );
        items
    }

    pub(super) fn render_inbox(&self, cx: &Context<Self>) -> Option<Div> {
        let mut items = self.inbox();
        items.retain(|(id, _)| self.is_listed(Some(*id)));
        if items.is_empty() {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_col()
                .mb(px(6.))
                .child(section_label(tr("app.alerts.inbox")))
                .children(items.into_iter().filter_map(|(id, state)| {
                    let (w, t) = self.find_tab(id)?;
                    let ws = &self.workspaces[w];
                    let label = format!("{} · {}", ws.name, tab_label(&ws.tabs[t], cx));
                    Some(
                        div()
                            .id(("inbox", id))
                            .px(px(10.))
                            .py(px(5.))
                            .rounded(px(6.))
                            .flex()
                            .justify_between()
                            .gap(px(8.))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::selection()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.go_to(&Target::Tab(id), window, cx);
                            }))
                            .child(div().min_w(px(0.)).truncate().child(label))
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(theme::modified())
                                    .child(state),
                            ),
                    )
                })),
        )
    }
}

fn unread(alerts: &[Alert]) -> usize {
    alerts.iter().filter(|a| !a.read).count()
}

/// 알림이 가리키는 탭을 지금 보고 있는지(창이 앞에 있고 그 탭이 어느 칸이든 보임).
fn seen(target: Option<&Target>, window_active: bool, shown: impl Fn(usize) -> bool) -> bool {
    window_active && matches!(target, Some(Target::Tab(id)) if shown(*id))
}

/// The name an alert title gives its source tab. The workspace name alone made every tab of one
/// workspace read the same, so it is added only to tell workspaces apart.
fn source_name(
    workspaces: &[Workspace],
    id: usize,
    label: impl Fn(&crate::workspace::Tab) -> String,
) -> String {
    workspaces
        .iter()
        .find_map(|ws| {
            let label = label(ws.tabs.iter().find(|t| t.id == id)?);
            Some(if workspaces.len() > 1 {
                format!("{label} ({})", ws.name)
            } else {
                label
            })
        })
        .unwrap_or_default()
}

/// 탭 배지 글. 9를 넘으면 `9+`.
pub(super) fn badge_text(n: usize) -> String {
    if n > 9 { "9+".to_owned() } else { n.to_string() }
}

#[cfg(test)]
mod tests {
    use super::{Alert, Jump, Panel, Target, badge_text, group_root, resolve, seen, source_name, unread};
    use crate::workspace::{Tab, TabKind, Workspace};
    use std::path::PathBuf;

    fn workspace(root: &str) -> Workspace {
        Workspace::open(PathBuf::from(root))
    }

    #[test]
    fn counts_only_unread_alerts() {
        let alert = |id, read| Alert {
            id,
            title: String::new(),
            body: String::new(),
            failed: false,
            at: std::time::SystemTime::UNIX_EPOCH,
            target: None,
            read,
            ask: None,
            wait: false,
            by_mode: false,
        };
        let mut list = vec![alert(0, false), alert(1, true), alert(2, false)];
        assert_eq!(unread(&list), 2);
        list[0].read = true;
        assert_eq!(unread(&list), 1);
        assert_eq!(unread(&[]), 0);
    }

    #[test]
    fn rings_only_when_not_looking() {
        let shown = |id| id == 3;
        assert!(seen(Some(&Target::Tab(3)), true, shown));
        // 창이 뒤에 있거나 다른 탭이면 울린다.
        assert!(!seen(Some(&Target::Tab(3)), false, shown));
        assert!(!seen(Some(&Target::Tab(4)), true, shown));
        assert!(!seen(None, true, shown));
        assert_eq!(badge_text(3), "3");
        assert_eq!(badge_text(9), "9");
        assert_eq!(badge_text(10), "9+");
    }

    #[test]
    fn source_name_is_the_tab_not_the_workspace() {
        let mut ws = workspace("/nowhere/ws");
        for title in ["first", "second"] {
            let mut tab = Tab::new(TabKind::Shell, ws.root.clone());
            tab.title = Some(title.to_owned());
            ws.tabs.push(tab);
        }
        let second = ws.tabs[2].id;
        let label = |t: &Tab| t.title.clone().unwrap_or_default();
        let mut list = vec![ws];
        assert_eq!(source_name(&list, second, label), "second");
        // With several workspaces open the workspace is named too.
        list.push(workspace("/nowhere/other"));
        let ws_name = list[0].name.clone();
        assert_eq!(source_name(&list, second, label), format!("second ({ws_name})"));
        assert_eq!(source_name(&list, usize::MAX, label), "");
    }

    #[test]
    fn tab_target_finds_the_tab_until_it_closes() {
        let mut a = workspace("/nowhere/a");
        let mut b = workspace("/nowhere/b");
        b.tabs.push(Tab::new(TabKind::Shell, b.root.clone()));
        let id = b.tabs[1].id;
        a.tabs.push(Tab::new(TabKind::Shell, a.root.clone()));
        let mut list = vec![a, b];
        assert_eq!(resolve(&Target::Tab(id), &list), Some(Jump::Tab(1, 1)));
        list[1].tabs.remove(1);
        assert_eq!(resolve(&Target::Tab(id), &list), None);
    }

    #[test]
    fn group_root_follows_the_tab_and_is_none_without_a_workspace() {
        let mut list = vec![workspace("/nowhere/a"), workspace("/nowhere/b")];
        let (a, b) = (list[0].root.clone(), list[1].root.clone());
        let tab = Tab::new(TabKind::Shell, a.clone());
        let target = Target::Tab(tab.id);
        list[0].tabs.push(tab);
        assert_eq!(group_root(&target, &list), Some(a.as_path()));
        let tab = list[0].tabs.pop().unwrap();
        list[1].tabs.push(tab);
        assert_eq!(group_root(&target, &list), Some(b.as_path()));
        for target in [
            Target::File(b.join("x.rs")),
            Target::Workspace(b.clone()),
            Target::Git(b.join("repo")),
            Target::Settings(b.clone()),
            Target::Logins(b.clone()),
        ] {
            assert_eq!(group_root(&target, &list), Some(b.as_path()), "{target:?}");
        }
        for target in [Target::Update, Target::Reveal("/tmp/x".into()), Target::Tab(usize::MAX)] {
            assert_eq!(group_root(&target, &list), None, "{target:?}");
        }
    }

    #[test]
    fn file_target_prefers_its_tab_then_its_workspace() {
        let mut list = vec![workspace("/nowhere/a"), workspace("/nowhere/a/inner")];
        let file = PathBuf::from("/nowhere/a/inner/x.rs");
        let target = Target::File(file.clone());
        // 겹친 워크스페이스는 더 깊은 쪽으로 간다.
        assert_eq!(
            resolve(&target, &list),
            Some(Jump::Workspace(1, Some(Panel::Files)))
        );
        let mut tab = Tab::new(TabKind::Shell, list[0].root.clone());
        tab.file = Some(file);
        list[0].tabs.push(tab);
        assert_eq!(resolve(&target, &list), Some(Jump::Tab(0, 1)));
        let outside = Target::File(PathBuf::from("/elsewhere/y.rs"));
        assert_eq!(resolve(&outside, &list), None);
    }

    #[test]
    fn git_target_prefers_a_graph_tab_of_that_repo() {
        let mut list = vec![workspace("/nowhere/ws")];
        let target = Target::Git(PathBuf::from("/nowhere/ws/repo"));
        assert_eq!(
            resolve(&target, &list),
            Some(Jump::Workspace(0, Some(Panel::SourceControl)))
        );
        // 다른 저장소를 고른 그래프 탭은 건너뛴다.
        let mut other = Tab::new(TabKind::Graph, list[0].root.clone());
        other.repo = Some(PathBuf::from("/nowhere/ws/other"));
        list[0].tabs.push(other);
        list[0].tabs.push(Tab::new(
            TabKind::Graph,
            PathBuf::from("/nowhere/ws/repo/src"),
        ));
        assert_eq!(resolve(&target, &list), Some(Jump::Tab(0, 2)));
    }

    #[test]
    fn workspace_settings_and_update_targets() {
        let list = vec![workspace("/nowhere/ws")];
        let root = PathBuf::from("/nowhere/ws");
        assert_eq!(
            resolve(&Target::Workspace(root.clone()), &list),
            Some(Jump::Workspace(0, None))
        );
        assert_eq!(
            resolve(&Target::Settings(root), &list),
            Some(Jump::Workspace(0, Some(Panel::Settings)))
        );
        assert_eq!(
            resolve(&Target::Workspace(PathBuf::from("/closed")), &list),
            None
        );
        assert_eq!(resolve(&Target::Update, &[]), Some(Jump::Update));
    }

    #[test]
    fn logins_open_settings_and_reveal_stays_outside_the_window() {
        let list = vec![workspace("/nowhere/ws")];
        assert_eq!(
            resolve(&Target::Logins(PathBuf::from("/nowhere/ws")), &list),
            Some(Jump::Workspace(0, Some(Panel::Settings)))
        );
        assert_eq!(resolve(&Target::Logins(PathBuf::from("/closed")), &list), None);
        assert_eq!(
            resolve(&Target::Reveal(PathBuf::from("/nowhere/ws/a.rs")), &list),
            None
        );
    }

    #[test]
    fn git_target_outside_every_workspace_goes_nowhere() {
        let list = vec![workspace("/nowhere/ws")];
        assert_eq!(resolve(&Target::Git(PathBuf::from("/elsewhere/repo")), &list), None);
    }
}
