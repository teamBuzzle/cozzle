//! 종료했다가 다시 켤 때 복원할 상태. `~/.config/cozzle/session.json`에 둔다.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::sessions::Agent;
use crate::workspace::TabKind;

pub struct Saved {
    pub workspaces: Vec<SavedWorkspace>,
    pub active_workspace: usize,
    pub active_tab: usize,
    pub split: Option<SavedSplit>,
    /// 좌측 사이드바와 우측 패널. 예전 파일에는 없다.
    pub sidebar: Option<Side>,
    pub inspector: Option<Side>,
}

/// 사이드바 하나의 넓이와 접힘.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Side {
    pub width: f32,
    pub hidden: bool,
}

/// 나눠 보던 두 칸. 탭은 워크스페이스 안의 순서로 적는다.
pub struct SavedSplit {
    pub workspace: usize,
    /// 칸마다 보이던 탭.
    pub panes: [usize; 2],
    /// 둘째 칸(오른쪽·아래)에 든 탭. 예전 파일은 둘째 칸에 보이던 탭 하나다.
    pub second: Vec<usize>,
    pub active: usize,
    pub down: bool,
    pub ratio: f32,
}

pub struct SavedWorkspace {
    pub root: PathBuf,
    pub open: bool,
    pub tabs: Vec<SavedTab>,
}

pub struct SavedTab {
    pub kind: TabKind,
    pub cwd: PathBuf,
    pub title: Option<String>,
    /// 브라우저 탭이 보던 주소.
    pub url: Option<String>,
    /// 편집 탭이 열던 파일.
    pub file: Option<PathBuf>,
    /// Git 그래프 탭이 고른 저장소.
    pub repo: Option<PathBuf>,
    /// 터미널에서 돌던 에이전트와 그 세션 번호.
    pub resume: Option<(Agent, String)>,
    /// 편집 탭이 미리보기 탭이었는지.
    pub preview: bool,
}

fn path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".config/cozzle/session.json"))
}

fn kind_name(kind: TabKind) -> &'static str {
    match kind {
        TabKind::Shell => "terminal",
        TabKind::Browser => "browser",
        TabKind::Graph => "graph",
        TabKind::Editor => "editor",
        TabKind::Subagent => "subagent",
    }
}

fn agent_name(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "claude",
        Agent::Codex => "codex",
    }
}

/// 세션을 이어서 여는 명령. 번호에 셸 특수 문자가 있으면 만들지 않는다.
pub fn resume_command(agent: Agent, id: &str) -> Option<String> {
    let safe = !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    safe.then(|| match agent {
        Agent::Claude => format!("claude --resume {id}\n"),
        Agent::Codex => format!("codex resume {id}\n"),
    })
}

fn to_json(saved: &Saved) -> Value {
    json!({
        "activeWorkspace": saved.active_workspace,
        "activeTab": saved.active_tab,
        "split": saved.split.as_ref().map(|s| json!({
            "workspace": s.workspace,
            "panes": s.panes,
            "second": s.second,
            "active": s.active,
            "down": s.down,
            "ratio": s.ratio,
        })),
        "sidebar": saved.sidebar.map(side_json),
        "inspector": saved.inspector.map(side_json),
        "workspaces": saved.workspaces.iter().map(|ws| json!({
            "root": ws.root,
            "open": ws.open,
            "tabs": ws.tabs.iter().map(|tab| json!({
                "kind": kind_name(tab.kind),
                "cwd": tab.cwd,
                "title": tab.title,
                "url": tab.url,
                "file": tab.file,
                "preview": tab.preview,
                "repo": tab.repo,
                "resume": tab.resume.as_ref().map(|(agent, id)| json!({ "agent": agent_name(*agent), "id": id })),
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

fn side_json(side: Side) -> Value {
    json!({ "width": side.width, "hidden": side.hidden })
}

fn side_from(value: &Value) -> Option<Side> {
    Some(Side {
        width: value["width"].as_f64()? as f32,
        hidden: value["hidden"].as_bool().unwrap_or(false),
    })
}

fn from_json(value: &Value) -> Option<Saved> {
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let workspaces = value["workspaces"]
        .as_array()?
        .iter()
        .filter_map(|ws| {
            Some(SavedWorkspace {
                root: PathBuf::from(ws["root"].as_str()?),
                open: ws["open"].as_bool().unwrap_or(true),
                tabs: ws["tabs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|tab| {
                        let kind = match tab["kind"].as_str()? {
                            "terminal" => TabKind::Shell,
                            "browser" => TabKind::Browser,
                            "graph" => TabKind::Graph,
                            "editor" => TabKind::Editor,
                            "subagent" => TabKind::Subagent,
                            _ => return None,
                        };
                        let resume = tab["resume"].as_object().and_then(|r| {
                            let agent = match r.get("agent")?.as_str()? {
                                "claude" => Agent::Claude,
                                "codex" => Agent::Codex,
                                _ => return None,
                            };
                            Some((agent, r.get("id")?.as_str()?.to_owned()))
                        });
                        Some(SavedTab {
                            kind,
                            cwd: PathBuf::from(tab["cwd"].as_str().unwrap_or_default()),
                            title: text(&tab["title"]),
                            url: text(&tab["url"]),
                            file: text(&tab["file"]).map(PathBuf::from),
                            repo: text(&tab["repo"]).map(PathBuf::from),
                            resume,
                            preview: tab["preview"].as_bool().unwrap_or(false),
                        })
                    })
                    .collect(),
            })
        })
        .collect::<Vec<_>>();
    (!workspaces.is_empty()).then(|| Saved {
        workspaces,
        active_workspace: value["activeWorkspace"].as_u64().unwrap_or(0) as usize,
        active_tab: value["activeTab"].as_u64().unwrap_or(0) as usize,
        split: split_from_json(&value["split"]),
        sidebar: side_from(&value["sidebar"]),
        inspector: side_from(&value["inspector"]),
    })
}

fn split_from_json(value: &Value) -> Option<SavedSplit> {
    let index = |v: &Value| v.as_u64().map(|n| n as usize);
    let panes = value["panes"].as_array()?;
    let panes = [index(panes.first()?)?, index(panes.get(1)?)?];
    let second = match value["second"].as_array() {
        Some(list) => list.iter().filter_map(index).collect(),
        None => vec![panes[1]],
    };
    Some(SavedSplit {
        workspace: index(&value["workspace"])?,
        panes,
        second,
        active: index(&value["active"]).unwrap_or(0).min(1),
        down: value["down"].as_bool().unwrap_or(false),
        ratio: value["ratio"].as_f64().unwrap_or(0.5) as f32,
    })
}

pub fn load() -> Option<Saved> {
    let text = fs::read_to_string(path()?).ok()?;
    from_json(&serde_json::from_str(&text).ok()?)
}

/// 저장에 실패해도 앱은 계속 돈다. 다음 저장 때 다시 시도한다.
pub fn save(saved: &Saved) {
    let Some(path) = path() else { return };
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    // 반쯤 쓴 파일을 읽지 않게 임시 파일에 쓰고 바꿔 끼운다.
    let temp = path.with_extension("json.tmp");
    if fs::write(&temp, to_json(saved).to_string()).is_ok() {
        let _ = fs::rename(temp, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let saved = Saved {
            workspaces: vec![SavedWorkspace {
                root: "/tmp/a".into(),
                open: false,
                tabs: vec![
                    SavedTab {
                        kind: TabKind::Shell,
                        cwd: "/tmp/a/src".into(),
                        title: Some("dev".into()),
                        url: None,
                        file: None,
                        repo: None,
                        resume: Some((Agent::Claude, "abc-123".into())),
                        preview: false,
                    },
                    SavedTab {
                        kind: TabKind::Browser,
                        cwd: "/tmp/a".into(),
                        title: None,
                        url: Some("http://localhost:3000".into()),
                        file: None,
                        repo: None,
                        resume: None,
                        preview: false,
                    },
                    SavedTab {
                        kind: TabKind::Editor,
                        cwd: "/tmp/a".into(),
                        title: None,
                        url: None,
                        file: Some("/tmp/a/main.rs".into()),
                        repo: None,
                        resume: None,
                        preview: true,
                    },
                    SavedTab {
                        kind: TabKind::Graph,
                        cwd: "/tmp/a".into(),
                        title: None,
                        url: None,
                        file: None,
                        repo: Some("/tmp/a/sub".into()),
                        resume: None,
                        preview: false,
                    },
                ],
            }],
            active_workspace: 0,
            active_tab: 1,
            split: Some(SavedSplit {
                workspace: 0,
                panes: [1, 0],
                second: vec![0],
                active: 1,
                down: true,
                ratio: 0.3,
            }),
            sidebar: Some(Side {
                width: 312.,
                hidden: true,
            }),
            inspector: None,
        };
        let back = from_json(&to_json(&saved)).unwrap();
        assert_eq!(back.active_tab, 1);
        let split = back.split.as_ref().unwrap();
        assert_eq!((split.panes, split.active, split.down), ([1, 0], 1, true));
        assert_eq!(split.second, vec![0]);
        assert!((split.ratio - 0.3).abs() < 1e-6);
        assert_eq!(
            back.sidebar,
            Some(Side {
                width: 312.,
                hidden: true
            })
        );
        assert_eq!(back.inspector, None);
        let tabs = &back.workspaces[0].tabs;
        assert_eq!(tabs[0].resume.as_ref().unwrap().1, "abc-123");
        assert_eq!(tabs[1].url.as_deref(), Some("http://localhost:3000"));
        assert!(!back.workspaces[0].open);
        assert!(tabs[2].kind == TabKind::Editor && tabs[2].preview && !tabs[0].preview);
        assert_eq!(
            tabs[2].file.as_deref(),
            Some(std::path::Path::new("/tmp/a/main.rs"))
        );
        assert_eq!(
            tabs[3].repo.as_deref(),
            Some(std::path::Path::new("/tmp/a/sub"))
        );
    }

    #[test]
    fn refuses_unsafe_resume_ids() {
        assert_eq!(
            resume_command(Agent::Claude, "a-1").unwrap(),
            "claude --resume a-1\n"
        );
        assert!(resume_command(Agent::Codex, "x; rm -rf ~").is_none());
    }
}
