//! 알림 목록과 알림을 눌렀을 때 갈 곳. 앱 안 목록과 운영체제 알림이 같은 길로 간다.

use super::*;
use crate::notify::Target;

/// 알림이 가리키는 곳을 지금 열린 화면에서 찾은 결과.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Jump {
    /// (워크스페이스, 탭 자리)
    Tab(usize, usize),
    /// 워크스페이스로 가서 이 패널을 연다.
    Workspace(usize, Option<Panel>),
    Update,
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
/// 탭 번호는 실행마다 다시 매기므로 지난 실행에서 온 탭 번호는 `notify`가 미리 버린다.
pub(super) fn resolve(target: &Target, workspaces: &[Workspace]) -> Option<Jump> {
    let tab_where = |hit: &dyn Fn(&crate::workspace::Tab) -> bool| {
        workspaces
            .iter()
            .enumerate()
            .find_map(|(w, ws)| ws.tabs.iter().position(|t| hit(t)).map(|t| Jump::Tab(w, t)))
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

    /// 알림을 남기고 운영체제 알림으로도 띄운다. `target`은 누르면 갈 곳이다.
    pub(crate) fn alert_at(
        &mut self,
        target: Option<Target>,
        title: impl Into<String>,
        body: impl Into<String>,
        failed: bool,
    ) {
        let (title, body) = (title.into(), body.into());
        if let Some(Target::Tab(id)) = &target {
            self.tab_alerts.insert(*id, std::time::Instant::now());
        }
        // 사용자가 보고 있어도 운영체제 알림은 늘 띄운다. 끄려면 설정의 시스템 알림을 끈다.
        if self.settings.system_notifications {
            crate::notify::send(&title, &body, self.alert_seq, target.as_ref());
        }
        self.push_alert(target, title, body, failed);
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
                // 목록이 열려 있어도 읽지 않음으로 둔다. 읽음은 누르거나 "모두 읽음"으로만 바꾼다.
                read: false,
            },
        );
        self.alert_seq += 1;
        self.alerts.truncate(MAX_ALERTS);
    }

    /// 알림이 가리키는 곳으로 간다. 갈 곳이 없어졌으면 아무것도 바꾸지 않는다.
    pub(super) fn go_to(&mut self, target: &Target, window: &mut Window, cx: &mut Context<Self>) {
        match resolve(target, &self.workspaces) {
            Some(Jump::Tab(w, t)) => {
                self.workspaces[w].open = true;
                self.select_tab(w, t);
                // 나눠 보는 중이면 그 탭이 든 칸을 보이고 그 칸으로 옮긴다.
                self.sync_split();
                self.focus_active(window, cx);
            }
            Some(Jump::Workspace(w, panel)) => {
                if matches!(target, Target::Logins(_)) {
                    self.settings_tab = SettingsTab::Browser;
                }
                if w != self.active_workspace {
                    self.select_tab(w, 0);
                    self.focus_active(window, cx);
                }
                self.workspaces[w].open = true;
                if let Some(panel) = panel {
                    self.jump_panel(panel, cx);
                }
            }
            Some(Jump::Update) => self.updater.update(cx, |u, cx| u.reveal(cx)),
            None => {}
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

    pub(super) fn mark_alerts_read(&mut self) {
        for alert in &mut self.alerts {
            alert.read = true;
        }
    }
}

fn unread(alerts: &[Alert]) -> usize {
    alerts.iter().filter(|a| !a.read).count()
}

#[cfg(test)]
mod tests {
    use super::{Alert, Jump, Panel, Target, resolve, unread};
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
        };
        let mut list = vec![alert(0, false), alert(1, true), alert(2, false)];
        assert_eq!(unread(&list), 2);
        list[0].read = true;
        assert_eq!(unread(&list), 1);
        assert_eq!(unread(&[]), 0);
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
}
