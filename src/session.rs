//! 종료했다가 다시 켤 때 복원할 상태. `~/.config/cozzle/session.json`에 둔다.
//!
//! 업데이트로 다시 켤 때만 `restore.json`(0600)을 함께 남긴다: 터미널 스크롤백 글, 저장하지 않은 편집 글,
//! 다시 돌릴 명령. A quit that leaves unsaved editor text writes it too, with that text only. 다음에 켜서 읽으면 지운다.
//! Unsaved text stays there until it is saved or discarded, so a crash does not lose it. All cozzle apps share the
//! file: each entry names the app that shows its text, and an app changes only its own entries. 터미널 출력을 디스크에 쓰는 곳은 이 파일뿐이다.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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
    /// 우측 패널에서 보던 구역과 설정 탭(앱의 목록 순서).
    pub panel: Option<usize>,
    pub settings_tab: Option<usize>,
    /// 파일 패널 아래 "AI 편집 중" 묶음의 높이. 끌어서 정하기 전에는 없다.
    pub ai_edits_height: Option<f32>,
    /// Git graph column widths the user dragged (`graph_view::Columns` JSON).
    pub graph_columns: Option<Value>,
    /// 창 자리·크기와 모양. 다시 켤 때(업데이트 뒤 포함) 그대로 연다. 예전 파일에는 없다.
    pub window: Option<SavedWindow>,
}

/// 창 자리(화면 좌표, 논리 픽셀)와 모양.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedWindow {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// "windowed" · "maximized" · "fullscreen"
    pub mode: &'static str,
}

fn window_from(v: &Value) -> Option<SavedWindow> {
    let num = |k: &str| v[k].as_f64().map(|n| n as f32).filter(|n| n.is_finite());
    let (width, height) = (num("width")?, num("height")?);
    let mode = match v["mode"].as_str() {
        Some("maximized") => "maximized",
        Some("fullscreen") => "fullscreen",
        _ => "windowed",
    };
    (width >= 200. && height >= 150.).then_some(SavedWindow {
        x: num("x")?,
        y: num("y")?,
        width,
        height,
        mode,
    })
}

/// 사이드바 하나의 넓이와 접힘.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Side {
    pub width: f32,
    pub hidden: bool,
}

/// 예전 파일의 나눠 보던 두 칸. 지금은 읽기만 하고 칸 트리(`SavedWorkspace::layout`)로 옮긴다.
/// 탭은 워크스페이스 안의 순서로 적는다.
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
    /// An SSH remote workspace's target (`user@host:/path`). Older files do not have it.
    pub remote: Option<String>,
    pub open: bool,
    /// 칸 트리(`pane_tree::Layout::to_json`). 예전 파일에는 없고 `Saved::split`을 옮겨 쓴다.
    pub layout: Option<Value>,
    pub tabs: Vec<SavedTab>,
    /// Sub-workspaces: name and whether it is unfolded. A version without them skips this and
    /// `SavedTab::sub`, so every tab stays, directly in the workspace.
    pub subs: Vec<(String, bool)>,
}

/// Drawings a tab keeps across a restart; a file with more is cut here.
const MAX_DRAWINGS: usize = 100;

pub struct SavedTab {
    /// 탭 id. 다시 켜도 같은 id를 써서 지난 실행의 알림이 그 탭으로 간다.
    pub id: Option<usize>,
    /// `Tab::key`. Older files do not have it.
    pub key: Option<String>,
    pub kind: TabKind,
    pub cwd: PathBuf,
    pub title: Option<String>,
    /// `Tab::sub`.
    pub sub: Option<String>,
    /// 브라우저 탭이 보던 주소.
    pub url: Option<String>,
    /// The browser tab's named session (`Tab::browser_session`).
    pub browser_session: Option<String>,
    /// Drawings (`browser draw`) on that page, drawn again when it loads.
    pub drawings: Vec<Value>,
    /// 편집 탭이 열던 파일.
    pub file: Option<PathBuf>,
    /// Git 그래프 탭이 고른 저장소.
    pub repo: Option<PathBuf>,
    /// 터미널에서 돌던 에이전트와 그 세션 번호.
    pub resume: Option<(Agent, String)>,
    /// Another agent from the `agent_cli` table that ran here; restored with its documented resume line.
    pub cont: Option<&'static str>,
    /// The session ID that agent's cozzle hooks reported, so the restart continues that session.
    pub cont_id: Option<String>,
    /// 편집 탭이 미리보기 탭이었는지.
    pub preview: bool,
    /// 편집 탭의 커서(줄, 칸). 다시 열면 그 자리로 간다.
    pub cursor: Option<(u32, u32)>,
    /// 업데이트로 다시 켤 때만 채운다(`restore.json`).
    pub restore: Restore,
    /// 터미널 호스트의 터미널 번호. 다시 켜면 이 터미널에 다시 붙는다.
    pub pty: Option<u64>,
    /// Columns and rows of that terminal, so it starts at them again and its program sees no other size.
    pub size: Option<(u16, u16)>,
    /// `Tab::spawned_by`, so an agent may still type into the tabs it made after a restart. Kept only
    /// when that tab comes back with the same id.
    pub spawned_by: Option<usize>,
    /// `Tab::grants`.
    pub grants: Vec<String>,
    /// `Tab::agents`: agent tab ids and `agent_cli` ids, kept the same way as `spawned_by`.
    pub agents: Vec<(usize, &'static str)>,
    /// `Tab::ssh`.
    pub ssh: SavedSsh,
    /// `Tab::used`; its agent tab is kept the same way as `spawned_by`.
    pub used: crate::workspace::Use,
}

/// What an SSH tab keeps over a restart. Who opened it is not kept: a restored tab was not started by
/// the user's click, so signing in again asks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedSsh {
    /// The user refused to let this tab sign in.
    pub declined: bool,
    /// `SshLogin::dest` of an `sftp` prompt.
    pub sftp: Option<String>,
    /// `SshLogin::dest` of a terminal opened with Connect outside that server's remote workspace.
    pub login: Option<String>,
}

/// What one tab hands to the next run: unsaved text after a quit, all of it after an update's restart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Restore {
    /// 터미널의 마지막 줄들. 새 프롬프트 앞에 흐리게 다시 보인다.
    pub scrollback: Vec<String>,
    /// 저장하지 않은 편집 글.
    pub buffer: Option<String>,
    /// When the file that text was based on was last changed.
    pub modified: Option<SystemTime>,
    /// 같은 탭에서 다시 돌릴 명령(줄 바꿈 없이).
    pub rerun: Option<String>,
}

impl Restore {
    pub fn is_empty(&self) -> bool {
        self == &Restore::default()
    }
}

/// 다시 켤 때 터미널마다 남기는 스크롤백 줄 수.
pub const SCROLLBACK_LINES: usize = 1000;

#[cfg(not(test))]
fn dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".config/cozzle"))
}

/// Tests never read or write the user's session and restore files.
#[cfg(test)]
fn dir() -> Option<PathBuf> {
    Some(crate::settings::test_dir())
}

fn path() -> Option<PathBuf> {
    Some(dir()?.join("session.json"))
}

fn restore_path() -> Option<PathBuf> {
    Some(dir()?.join("restore.json"))
}

pub fn kind_name(kind: TabKind) -> &'static str {
    match kind {
        TabKind::Shell => "terminal",
        TabKind::Browser => "browser",
        TabKind::Graph => "graph",
        TabKind::Editor => "editor",
        TabKind::Subagent => "subagent",
        TabKind::Files => "files",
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
        "panel": saved.panel,
        "settingsTab": saved.settings_tab,
        "aiEditsHeight": saved.ai_edits_height,
        "graphColumns": saved.graph_columns,
        "window": saved.window.map(|w| json!({
            "x": w.x, "y": w.y, "width": w.width, "height": w.height, "mode": w.mode,
        })),
        "workspaces": saved.workspaces.iter().map(|ws| json!({
            "root": ws.root,
            "remote": ws.remote,
            "open": ws.open,
            "layout": ws.layout,
            "subs": (!ws.subs.is_empty()).then(|| ws.subs.iter().map(|(name, open)| json!({ "name": name, "open": open })).collect::<Vec<_>>()),
            "tabs": ws.tabs.iter().map(tab_json).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

fn tab_json(tab: &SavedTab) -> Value {
    json!({
        "id": tab.id,
        "key": tab.key,
        "kind": kind_name(tab.kind),
        "cwd": tab.cwd,
        "title": tab.title,
        "sub": tab.sub,
        "url": tab.url,
        "browserSession": tab.browser_session,
        "drawings": (!tab.drawings.is_empty()).then_some(&tab.drawings),
        "file": tab.file,
        "preview": tab.preview,
        "cursor": tab.cursor.map(|(l, c)| [l, c]),
        "pty": tab.pty,
        "size": tab.size.map(|(columns, rows)| [columns, rows]),
        "spawnedBy": tab.spawned_by,
        "grants": (!tab.grants.is_empty()).then_some(&tab.grants),
        "agents": (!tab.agents.is_empty()).then(|| tab.agents.iter().map(|(id, agent)| json!([id, agent])).collect::<Vec<_>>()),
        "ssh": (tab.ssh != SavedSsh::default()).then(|| json!({ "declined": tab.ssh.declined, "sftp": tab.ssh.sftp, "login": tab.ssh.login })),
        "used": tab.used.made.then(|| json!({
            "user": tab.used.user, "by": tab.used.by, "at": tab.used.at, "held": tab.used.held,
        })),
        "repo": tab.repo,
        "resume": tab.resume.as_ref().map(|(agent, id)| json!({ "agent": agent_name(*agent), "id": id })),
        "continue": tab.cont,
        "continueId": tab.cont_id,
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
                remote: text(&ws["remote"]),
                open: ws["open"].as_bool().unwrap_or(true),
                layout: ws.get("layout").filter(|v| v.is_object()).cloned(),
                subs: ws["subs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|sub| Some((text(&sub["name"])?, sub["open"].as_bool().unwrap_or(true))))
                    .collect(),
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
                            "files" => TabKind::Files,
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
                            id: tab["id"].as_u64().map(|id| id as usize),
                            key: tab["key"]
                                .as_str()
                                .filter(|k| crate::checkpoints::valid_key(k))
                                .map(str::to_owned),
                            kind,
                            cwd: PathBuf::from(tab["cwd"].as_str().unwrap_or_default()),
                            title: text(&tab["title"]),
                            sub: text(&tab["sub"]),
                            url: text(&tab["url"]),
                            // Names saved before capital letters were refused reopen in the
                            // lowercase session, not in the user's default store.
                            browser_session: text(&tab["browserSession"])
                                .map(|s| s.to_ascii_lowercase())
                                .filter(|s| crate::browser_session::check_name(s).is_ok()),
                            drawings: tab["drawings"]
                                .as_array()
                                .map(|d| {
                                    let shapes = d.iter().filter(|d| d.is_object());
                                    shapes.take(MAX_DRAWINGS).cloned().collect()
                                })
                                .unwrap_or_default(),
                            file: text(&tab["file"]).map(PathBuf::from),
                            repo: text(&tab["repo"]).map(PathBuf::from),
                            resume,
                            cont: tab["continue"]
                                .as_str()
                                .and_then(crate::agent_cli::by_id)
                                .filter(|c| c.resume_command().is_some())
                                .map(|c| c.id),
                            cont_id: tab["continueId"]
                                .as_str()
                                .filter(|id| crate::sessions::safe_id(id))
                                .map(str::to_owned),
                            preview: tab["preview"].as_bool().unwrap_or(false),
                            cursor: tab["cursor"].as_array().and_then(|c| {
                                Some((c.first()?.as_u64()? as u32, c.get(1)?.as_u64()? as u32))
                            }),
                            restore: Restore::default(),
                            pty: tab["pty"].as_u64(),
                            size: tab["size"].as_array().and_then(|s| {
                                let side = |i: usize| u16::try_from(s.get(i)?.as_u64()?).ok();
                                Some((side(0)?, side(1)?))
                            }),
                            spawned_by: tab["spawnedBy"].as_u64().map(|id| id as usize),
                            ssh: SavedSsh {
                                declined: tab["ssh"]["declined"].as_bool().unwrap_or(false),
                                sftp: text(&tab["ssh"]["sftp"]),
                                login: text(&tab["ssh"]["login"]),
                            },
                            grants: tab["grants"].as_array().into_iter().flatten().filter_map(|g| g.as_str().map(str::to_owned)).collect(),
                            agents: tab["agents"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|a| {
                                    let id = a.get(0)?.as_u64()? as usize;
                                    Some((id, crate::agent_cli::by_id(a.get(1)?.as_str()?)?.id))
                                })
                                .collect(),
                            used: crate::workspace::Use {
                                made: tab["used"].is_object(),
                                user: tab["used"]["user"].as_bool().unwrap_or(true),
                                by: tab["used"]["by"].as_u64().map(|id| id as usize),
                                at: tab["used"]["at"].as_u64().unwrap_or(0),
                                held: tab["used"]["held"].as_str().map(str::to_owned),
                            },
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
        panel: value["panel"].as_u64().map(|n| n as usize),
        settings_tab: value["settingsTab"].as_u64().map(|n| n as usize),
        ai_edits_height: value["aiEditsHeight"].as_f64().map(|h| h as f32),
        graph_columns: value.get("graphColumns").filter(|v| v.is_object()).cloned(),
        window: window_from(&value["window"]),
    })
}

/// `restore.json` 내용. 탭은 session.json의 (워크스페이스, 탭) 순서로 적는다.
fn entries_of(saved: &Saved) -> Vec<Value> {
    saved
        .workspaces
        .iter()
        .enumerate()
        .flat_map(|(w, ws)| ws.tabs.iter().enumerate().map(move |(t, tab)| (w, &ws.root, t, tab)))
        .filter(|(_, _, _, tab)| !tab.restore.is_empty())
        .map(|(w, root, t, tab)| {
            json!({
                "w": w,
                "t": t,
                "root": root,
                "scrollback": tab.restore.scrollback,
                "file": tab.file,
                "buffer": tab.restore.buffer,
                "modified": tab.restore.modified.and_then(nanos),
                "rerun": tab.restore.rerun,
            })
        })
        .collect()
}

fn nanos(time: SystemTime) -> Option<u64> {
    time.duration_since(UNIX_EPOCH).ok()?.as_nanos().try_into().ok()
}

/// `restore.json`을 탭에 붙인다. 모양이 다른 항목은 버린다.
/// Another cozzle may have written its own tabs to session.json since, so text goes only to its own file's tab.
fn merge_restore(saved: &mut Saved, entries: &[Value]) {
    for entry in entries {
        let (Some(w), Some(t)) = (entry["w"].as_u64(), entry["t"].as_u64()) else {
            continue;
        };
        let (w, t) = (w as usize, t as usize);
        if held_by_another_app(entry) {
            continue;
        }
        let place = match entry["file"].as_str().map(PathBuf::from) {
            None => Some((w, t)),
            file => {
                let tabs = saved.workspaces.iter().enumerate();
                let mut places = tabs
                    .flat_map(|(w, ws)| ws.tabs.iter().enumerate().map(move |(t, tab)| ((w, t), tab)))
                    .filter(|(_, tab)| tab.file == file && tab.restore.buffer.is_none())
                    .map(|(place, _)| place)
                    .peekable();
                let first = places.peek().copied();
                places.find(|place| *place == (w, t)).or(first)
            }
        };
        let Some(tab) = place.and_then(|(w, t)| saved.workspaces.get_mut(w)?.tabs.get_mut(t)) else {
            continue;
        };
        tab.restore = restore_of(entry);
    }
}

fn restore_of(entry: &Value) -> Restore {
    let text = |v: &Value| v.as_str().map(str::to_owned);
    Restore {
        scrollback: entry["scrollback"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| l.as_str().map(str::to_owned))
            .collect(),
        buffer: text(&entry["buffer"]),
        modified: entry["modified"].as_u64().map(|n| UNIX_EPOCH + Duration::from_nanos(n)),
        rerun: text(&entry["rerun"]).filter(|c| !c.contains(['\n', '\r'])),
    }
}

fn is_mine(entry: &Value) -> bool {
    entry["app"].as_u64() == Some(std::process::id().into())
}

fn held_by_another_app(entry: &Value) -> bool {
    let app = entry["app"].as_u64().and_then(|pid| u32::try_from(pid).ok());
    !is_mine(entry) && app.is_some_and(crate::pty_proto::app_runs)
}

/// No file means no entries. Any other failure is an error, so that nobody deletes texts they could not read.
fn read_entries() -> std::io::Result<Vec<Value>> {
    let path = restore_path().ok_or(std::io::ErrorKind::NotFound)?;
    let text = match fs::read_to_string(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        text => text?,
    };
    let mut value: Value = serde_json::from_str(&text)?;
    let tabs = (value["version"].as_u64() == Some(1)).then(|| value["tabs"].as_array_mut()).flatten();
    tabs.map(std::mem::take).ok_or_else(|| std::io::ErrorKind::InvalidData.into())
}

/// Changes the entries of `restore.json` while no other cozzle does. Without entries there is no file.
fn change_entries(change: impl FnOnce(&mut Vec<Value>)) -> std::io::Result<()> {
    let path = restore_path().ok_or(std::io::ErrorKind::NotFound)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    // Windows refuses to empty a file that another app has locked.
    let lock = fs::OpenOptions::new().write(true).create(true).truncate(false).open(path.with_extension("lock"))?;
    // Others hold it for one small write. A stuck one must not stop the quit.
    let deadline = Instant::now() + Duration::from_secs(1);
    while matches!(lock.try_lock(), Err(fs::TryLockError::WouldBlock)) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    let before = read_entries()?;
    let mut entries = before.clone();
    change(&mut entries);
    if entries.is_empty() {
        return match fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    if entries == before {
        return Ok(());
    }
    write_private(&path, &json!({ "version": 1, "tabs": entries }).to_string())
}

/// Whether this app may still have entries with text.
static HAS_TEXTS: AtomicBool = AtomicBool::new(false);

/// Before `load` in an app that restores: the texts that no running app shows become this app's.
pub fn claim_texts() -> std::io::Result<()> {
    if read_entries()?.is_empty() {
        return Ok(());
    }
    change_entries(|entries| {
        for entry in entries.iter_mut().filter(|e| e["buffer"].is_string() && !held_by_another_app(e)) {
            entry["app"] = std::process::id().into();
            HAS_TEXTS.store(true, Ordering::Relaxed);
        }
    })
}

/// The texts this app claimed, with their files and the folders of their workspaces.
pub fn claimed_texts() -> Vec<(PathBuf, Option<PathBuf>, Restore)> {
    let mine = read_entries().unwrap_or_default().into_iter().filter(is_mine);
    let path = |v: &Value| v.as_str().map(PathBuf::from);
    mine.filter_map(|e| Some((path(&e["file"])?, path(&e["root"]), restore_of(&e)))).collect()
}

/// Forgets this app's texts of files that `is_unsaved` denies: they were saved or discarded.
pub fn forget_texts(is_unsaved: impl Fn(&Path) -> bool) -> std::io::Result<()> {
    if !HAS_TEXTS.load(Ordering::Relaxed) {
        return Ok(());
    }
    change_entries(|entries| {
        entries.retain(|e| !is_mine(e) || e["file"].as_str().is_some_and(|f| is_unsaved(Path::new(f))));
        HAS_TEXTS.store(entries.iter().any(is_mine), Ordering::Relaxed);
    })
}

/// 남에게 보이지 않게(0600) 임시 파일에 쓰고 바꿔 끼운다.
pub(crate) fn write_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("tmp");
    let _ = fs::remove_file(&temp);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&temp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(temp, path)
}

/// 업데이트로 다시 켜기 직전에 부른다. session.json과 restore.json을 같은 탭 순서로 쓴다.
/// Texts of other apps stay, also a different text of the same file: each comes back in its own tab.
pub fn save_with_restore(saved: &Saved) -> std::io::Result<()> {
    save(saved);
    let new = entries_of(saved);
    // A file that cannot be understood is moved aside, or the new texts would have no place.
    if !new.is_empty()
        && read_entries().is_err_and(|e| e.kind() == std::io::ErrorKind::InvalidData || e.kind() == std::io::ErrorKind::UnexpectedEof)
        && let Some(path) = restore_path()
    {
        fs::rename(&path, path.with_extension("unreadable.json"))?;
    }
    change_entries(|entries| {
        entries.retain(|e| !is_mine(e));
        if !new.is_empty() {
            // What is not text belongs to the session.json that was just replaced.
            let is_new = |e: &Value| new.iter().any(|n| n["file"] == e["file"] && n["buffer"] == e["buffer"]);
            entries.retain(|e| e["buffer"].is_string() && !is_new(e));
            entries.extend(new);
        }
    })
}

/// 복원을 마쳤으면 지운다. 저장하지 않은 글은 남긴다(`forget_texts`).
pub fn clear_restore() {
    if read_entries().is_ok_and(|entries| !entries.is_empty()) {
        let _ = change_entries(|entries| entries.retain(|e| e["buffer"].is_string()));
    }
}

/// 새 프롬프트 앞에 다시 보일 글: 머리 줄, 흐린 줄들, 색 되돌리기.
pub fn replay_text(header: &str, lines: &[String]) -> String {
    let mut out = String::from("\x1b[2m");
    for line in lines {
        // 제어 문자는 빼서 옛 출력이 터미널 상태를 바꾸지 못하게 한다.
        out.extend(line.chars().filter(|c| !c.is_control()));
        out.push_str("\r\n");
    }
    out.push_str(header);
    out.push_str("\x1b[0m\r\n");
    out
}

/// 다시 보일 글을 0600 파일로 남긴다. 셸이 읽고 바로 지운다.
pub fn write_replay(tab: usize, text: &str) -> Option<PathBuf> {
    let path = dir()?
        .join("restore")
        .join(format!("replay-{}-{tab}.txt", std::process::id()));
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        use std::os::unix::fs::PermissionsExt;
        fs::create_dir_all(parent).ok()?;
        fs::set_permissions(parent, fs::Permissions::from_mode(0o700)).ok()?;
    }
    write_private(&path, text).ok()?;
    Some(path)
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
    let mut saved = from_json(&serde_json::from_str(&text).ok()?)?;
    merge_restore(&mut saved, &read_entries().unwrap_or_default());
    Some(saved)
}

/// Counts the snapshots taken on the UI thread, so each save knows how new its state is.
static TAKEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// The stamp and text of the last session.json this app wrote.
static WRITTEN: std::sync::Mutex<(u64, String)> = std::sync::Mutex::new((0, String::new()));

/// Call when the state is read, before any slow work, and pass the result to `save_at`.
pub fn stamp() -> u64 {
    TAKEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

/// Whether a periodic save should write: not when a newer state was already written, and not when
/// the text is what the file already holds. Records the stamp either way.
fn worth_writing(written: &mut (u64, String), stamp: u64, text: &str) -> bool {
    if stamp < written.0 {
        return false;
    }
    written.0 = stamp;
    written.1 != text
}

/// Writes now, even when nothing changed (on quit another running cozzle may have written since).
/// A failed save does not stop the app; the next save tries again.
pub fn save(saved: &Saved) {
    write(saved, stamp(), true);
}

/// The periodic save, which may run on a background thread and finish late: a state older than the
/// one already written is dropped, and an unchanged one is not written again.
pub fn save_at(saved: &Saved, stamp: u64) {
    write(saved, stamp, false);
}

fn write(saved: &Saved, stamp: u64, force: bool) {
    let Some(path) = path() else { return };
    let text = to_json(saved).to_string();
    let mut written = WRITTEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !worth_writing(&mut written, stamp, &text) && !force {
        return;
    }
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    // Written to a temporary file and swapped in, so a half-written file is never read.
    let temp = path.with_extension("json.tmp");
    if fs::write(&temp, &text).is_ok() && fs::rename(temp, path).is_ok() {
        written.1 = text;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periodic_save_skips_stale_and_unchanged_states() {
        let mut written = (0, String::new());
        assert!(worth_writing(&mut written, 2, "b"));
        written.1 = "b".into();
        // A slow save of an older state must not replace the newer one.
        assert!(!worth_writing(&mut written, 1, "a"));
        // Nothing changed: no write, but the stamp still moves on.
        assert!(!worth_writing(&mut written, 3, "b"));
        assert_eq!(written.0, 3);
        assert!(worth_writing(&mut written, 4, "c"));
    }

    #[test]
    fn round_trips() {
        let saved = Saved {
            workspaces: vec![SavedWorkspace {
                root: "/tmp/a".into(),
                remote: Some("me@h:/srv".into()),
                open: false,
                layout: Some(json!({ "root": { "tabs": [0, 1], "active": 1 }, "focused": 0 })),
                subs: vec![("api".into(), false), ("empty".into(), true)],
                tabs: vec![
                    SavedTab {
                        id: Some(7),
                        key: Some("0123456789abcdef".into()),
                        kind: TabKind::Shell,
                        cwd: "/tmp/a/src".into(),
                        title: Some("dev".into()),
                        sub: Some("api".into()),
                        url: None,
                        browser_session: None,
                        drawings: Vec::new(),
                        file: None,
                        repo: None,
                        resume: Some((Agent::Claude, "abc-123".into())),
                        cont: None,
                        cont_id: None,
                        preview: false,
                        cursor: None,
                        restore: Restore::default(),
                        pty: None,
                        size: None,
                        spawned_by: None,
                        grants: Vec::new(),
                        agents: Vec::new(),
                        ssh: Default::default(),
                        used: Default::default(),
                    },
                    SavedTab {
                        id: None,
                        key: None,
                        kind: TabKind::Browser,
                        cwd: "/tmp/a".into(),
                        title: None,
                        sub: None,
                        url: Some("http://localhost:3000".into()),
                        browser_session: None,
                        drawings: Vec::new(),
                        file: None,
                        repo: None,
                        resume: None,
                        cont: None,
                        cont_id: None,
                        preview: false,
                        cursor: None,
                        restore: Restore::default(),
                        pty: None,
                        size: None,
                        spawned_by: None,
                        grants: Vec::new(),
                        agents: Vec::new(),
                        ssh: Default::default(),
                        used: Default::default(),
                    },
                    SavedTab {
                        id: None,
                        key: None,
                        kind: TabKind::Editor,
                        cwd: "/tmp/a".into(),
                        title: None,
                        sub: None,
                        url: None,
                        browser_session: None,
                        drawings: Vec::new(),
                        file: Some("/tmp/a/main.rs".into()),
                        repo: None,
                        resume: None,
                        cont: None,
                        cont_id: None,
                        preview: true,
                        cursor: None,
                        restore: Restore::default(),
                        pty: None,
                        size: None,
                        spawned_by: None,
                        grants: Vec::new(),
                        agents: Vec::new(),
                        ssh: Default::default(),
                        used: Default::default(),
                    },
                    SavedTab {
                        id: None,
                        key: None,
                        kind: TabKind::Graph,
                        cwd: "/tmp/a".into(),
                        title: None,
                        sub: None,
                        url: None,
                        browser_session: None,
                        drawings: Vec::new(),
                        file: None,
                        repo: Some("/tmp/a/sub".into()),
                        resume: None,
                        cont: Some("gemini"),
                        cont_id: Some("4f1c-2b".into()),
                        preview: false,
                        cursor: None,
                        restore: Restore::default(),
                        pty: None,
                        size: None,
                        spawned_by: None,
                        grants: Vec::new(),
                        agents: Vec::new(),
                        ssh: Default::default(),
                        used: Default::default(),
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
            panel: Some(5),
            settings_tab: Some(1),
            ai_edits_height: Some(140.),
            graph_columns: Some(json!({ "author": 90.0 })),
            window: Some(SavedWindow {
                x: 10.,
                y: 20.,
                width: 1200.,
                height: 800.,
                mode: "maximized",
            }),
        };
        let back = from_json(&to_json(&saved)).unwrap();
        assert_eq!(back.ai_edits_height, Some(140.));
        assert_eq!(back.graph_columns, saved.graph_columns);
        assert_eq!(back.window, saved.window);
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
        assert_eq!(back.workspaces[0].remote.as_deref(), Some("me@h:/srv"));
        let tabs = &back.workspaces[0].tabs;
        assert_eq!(tabs[0].resume.as_ref().unwrap().1, "abc-123");
        // The checkpoint key survives a restart.
        assert_eq!(tabs[0].key.as_deref(), Some("0123456789abcdef"));
        assert_eq!(tabs[1].key, None);
        assert_eq!((tabs[0].cont, tabs[3].cont), (None, Some("gemini")));
        assert_eq!(tabs[3].cont_id.as_deref(), Some("4f1c-2b"));
        // Only table agents with a documented resume line come back; the line is never read from the file.
        let odd = json!({"workspaces": [{"root": "/a", "tabs": [
            {"kind": "terminal", "continue": "gemini; rm -rf ~"},
            {"kind": "terminal", "continue": "not-an-agent"},
            {"kind": "terminal", "continue": "aider", "continueId": "a b;c"},
        ]}]});
        let odd = from_json(&odd).unwrap();
        let conts: Vec<_> = odd.workspaces[0].tabs.iter().map(|t| t.cont).collect();
        assert_eq!(conts, vec![None, None, Some("aider")]);
        // A session ID with shell characters is dropped.
        assert_eq!(odd.workspaces[0].tabs[2].cont_id, None);
        assert_eq!((tabs[0].id, tabs[1].id), (Some(7), None));
        assert_eq!(tabs[1].url.as_deref(), Some("http://localhost:3000"));
        assert!(!back.workspaces[0].open);
        assert_eq!(back.workspaces[0].layout, saved.workspaces[0].layout);
        assert_eq!(back.workspaces[0].subs, saved.workspaces[0].subs);
        assert_eq!((tabs[0].sub.as_deref(), tabs[1].sub.as_deref()), (Some("api"), None));
        // A file from before sub-workspaces has none, and a workspace without any writes none.
        assert!(odd.workspaces[0].subs.is_empty() && to_json(&odd)["workspaces"][0]["subs"].is_null());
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
    fn browser_tabs_keep_their_address_and_drawings() {
        let drawing = json!({ "shape": "box", "target": "#main", "label": "here", "x": 1, "y": 2, "w": 3, "h": 4 });
        let saved = json!({"workspaces": [{"root": "/a", "tabs": [
            {"kind": "browser", "url": "https://a.test/", "drawings": [drawing, "junk"]},
            {"kind": "browser", "url": "https://b.test/", "browserSession": "qa"},
        ]}]});
        let back = from_json(&saved).unwrap();
        let tabs = &back.workspaces[0].tabs;
        assert_eq!(tabs[0].url.as_deref(), Some("https://a.test/"));
        assert_eq!(tabs[0].drawings, vec![drawing]);
        assert!(tabs[1].drawings.is_empty());
        assert_eq!(tabs[0].browser_session, None);
        assert_eq!(tabs[1].browser_session.as_deref(), Some("qa"));
        // Written back, the drawings come back again, and a tab without any writes none.
        let again = to_json(&back);
        assert_eq!(again["workspaces"][0]["tabs"][0]["drawings"][0]["label"], "here");
        assert!(again["workspaces"][0]["tabs"][1]["drawings"].is_null());
    }

    #[test]
    fn restore_round_trips_scrollback_and_unsaved_buffers() {
        let tab = |kind, restore| SavedTab {
            id: None,
            key: None,
            kind,
            cwd: "/tmp/a".into(),
            title: None,
            sub: None,
            url: None,
            browser_session: None,
            drawings: Vec::new(),
            file: Some("/tmp/a/x.rs".into()),
            repo: None,
            resume: None,
            cont: None,
            cont_id: None,
            preview: false,
            cursor: Some((12, 3)),
            restore,
            pty: Some(4),
            size: Some((111, 45)),
            spawned_by: Some(7),
            grants: vec!["digest".into()],
            agents: vec![(7, "claude"), (9, "no-such-agent")],
            ssh: SavedSsh { declined: true, sftp: Some("me@box.test:22".into()), login: Some("me@box.test:22".into()) },
            used: crate::workspace::Use {
                made: true,
                user: false,
                by: Some(7),
                at: 5,
                held: Some("https://a.test/form".into()),
            },
        };
        let shell = Restore {
            scrollback: vec!["$ npm run dev".into(), "ready on :3000".into()],
            rerun: Some("npm run dev".into()),
            ..Restore::default()
        };
        let editor = Restore {
            buffer: Some("fn main() {}\n// 고친 글".into()),
            modified: Some(UNIX_EPOCH + Duration::from_nanos(1_797_000_000_123_456_700)),
            ..Restore::default()
        };
        let saved = Saved {
            workspaces: vec![SavedWorkspace {
                root: "/tmp/a".into(),
                remote: None,
                open: true,
                layout: None,
                subs: Vec::new(),
                tabs: vec![
                    tab(TabKind::Shell, shell.clone()),
                    tab(TabKind::Browser, Restore::default()),
                    tab(TabKind::Editor, editor.clone()),
                ],
            }],
            active_workspace: 0,
            active_tab: 2,
            split: None,
            sidebar: None,
            inspector: None,
            panel: Some(5),
            settings_tab: Some(1),
            ai_edits_height: None,
            graph_columns: None,
            window: None,
        };
        let mut back = from_json(&to_json(&saved)).unwrap();
        // session.json에는 터미널 글·편집 글이 들어가지 않는다.
        let session = to_json(&saved).to_string();
        assert!(!session.contains("ready on") && !session.contains("고친 글"));
        merge_restore(&mut back, &entries_of(&saved));
        let tabs = &back.workspaces[0].tabs;
        assert_eq!(tabs[0].restore, shell);
        assert!(tabs[1].restore.is_empty());
        assert_eq!(tabs[2].restore, editor);
        assert_eq!(tabs[2].cursor, Some((12, 3)));
        assert_eq!(tabs[0].pty, Some(4));
        assert_eq!(tabs[0].size, Some((111, 45)));
        assert_eq!(tabs[0].spawned_by, Some(7), "the creating agent tab survives a restart");
        assert_eq!((tabs[0].used.made, tabs[0].used.user, tabs[0].used.by), (true, false, Some(7)));
        assert_eq!(tabs[0].used.held.as_deref(), Some("https://a.test/form"));
        let old = json!({ "workspaces": [{ "root": "/", "tabs": [{ "kind": "terminal", "cwd": "/" }] }] });
        let old = from_json(&old).expect("readable");
        assert!(!old.workspaces[0].tabs[0].used.made, "a tab without the record is the user's");
        assert_eq!(tabs[0].grants, ["digest"]);
        assert_eq!(tabs[0].agents, vec![(7, "claude")], "the owning agent survives; unknown agents drop");
        assert_eq!((back.panel, back.settings_tab), (Some(5), Some(1)));
        // 줄 바꿈이 든 명령은 받지 않는다.
        let mut other = from_json(&to_json(&saved)).unwrap();
        merge_restore(&mut other, &[json!({"w": 0, "t": 0, "rerun": "a\nb"}), json!({"w": 9, "t": 0})]);
        assert_eq!(other.workspaces[0].tabs[0].restore.rerun, None);
    }

    #[test]
    fn replay_is_dimmed_and_inert() {
        let text = replay_text("--", &["a\x1b]0;evil\x07b".into(), "c".into()]);
        assert_eq!(text, "\x1b[2ma]0;evilb\r\nc\r\n--\x1b[0m\r\n");
    }

    #[cfg(unix)]
    #[test]
    fn private_files_are_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("cozzle-restore-{}", std::process::id()));
        let path = dir.join("restore.json");
        write_private(&path, "{}").unwrap();
        write_private(&path, "{\"a\":1}").unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(fs::read_to_string(&path).unwrap(), "{\"a\":1}");
        fs::remove_dir_all(dir).unwrap();
    }

    /// One workspace with a terminal that has scrollback and a command to run again.
    fn one_terminal(rerun: Option<&str>) -> Saved {
        Saved {
            workspaces: vec![SavedWorkspace {
                root: "/tmp/w".into(),
                remote: None,
                open: true,
                layout: None,
                subs: Vec::new(),
                tabs: vec![SavedTab {
                    id: Some(1),
                    key: None,
                    kind: TabKind::Shell,
                    cwd: "/tmp/w".into(),
                    title: None,
                    sub: None,
                    url: None,
                    browser_session: None,
                    drawings: Vec::new(),
                    file: None,
                    repo: None,
                    resume: None,
                    cont: None,
                    cont_id: None,
                    preview: false,
                    cursor: None,
                    restore: Restore {
                        scrollback: vec!["built".into()],
                        buffer: None,
                        modified: None,
                        rerun: rerun.map(str::to_owned),
                    },
                    pty: None,
                    size: None,
                    spawned_by: None,
                    grants: Vec::new(),
                    agents: Vec::new(),
                    ssh: Default::default(),
                    used: Default::default(),
                }],
            }],
            active_workspace: 0,
            active_tab: 0,
            split: None,
            sidebar: None,
            inspector: None,
            panel: None,
            settings_tab: None,
            ai_edits_height: None,
            graph_columns: None,
            window: None,
        }
    }

    #[test]
    fn saved_session_loads_back_from_home() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::saved_session_loads_back_from_home"
        )) else {
            return;
        };
        assert!(load().is_none());
        save(&one_terminal(Some("make")));
        let file = home.join(".config/cozzle/session.json");
        assert!(file.is_file());
        let back = load().expect("just saved");
        assert_eq!(back.workspaces[0].root, PathBuf::from("/tmp/w"));
        // A plain save keeps terminal output out of the disk.
        assert!(back.workspaces[0].tabs[0].restore.is_empty());
        assert!(!fs::read_to_string(&file).unwrap().contains("built"));
        // A periodic save of an older state does not replace the newer file.
        save_at(&one_terminal(None), 0);
        assert!(load().is_some());
    }

    #[test]
    fn unsaved_text_goes_back_to_its_own_file_only() {
        let at = |file: &str| {
            let mut tab = one_terminal(None).workspaces.remove(0).tabs.remove(0);
            tab.restore = Restore::default();
            tab.kind = TabKind::Editor;
            tab.file = Some(file.into());
            tab
        };
        let mut saved = one_terminal(None);
        saved.workspaces[0].tabs = vec![at("/a"), at("/b")];
        saved.workspaces[0].tabs[0].restore.buffer = Some("text of a".into());
        let written = entries_of(&saved);
        // Another cozzle wrote its own tabs to session.json since.
        saved.workspaces[0].tabs = vec![at("/b"), at("/a")];
        merge_restore(&mut saved, &written);
        let tabs = &saved.workspaces[0].tabs;
        assert_eq!((&tabs[0].restore.buffer, tabs[1].restore.buffer.as_deref()), (&None, Some("text of a")));
        saved.workspaces[0].tabs = vec![at("/c")];
        merge_restore(&mut saved, &written);
        assert!(saved.workspaces[0].tabs[0].restore.is_empty());
    }

    /// Unix: the other running app is the test runner.
    #[cfg(unix)]
    #[test]
    fn each_app_changes_only_its_own_texts() {
        let Some(_home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::each_app_changes_only_its_own_texts"
        )) else {
            return;
        };
        // The temporary home is too long a path for the app files.
        let run = PathBuf::from(format!("/tmp/cozzle-run-{}", std::process::id()));
        // SAFETY: this child process runs only this test.
        unsafe { std::env::set_var("XDG_RUNTIME_DIR", &run) };
        let runner = std::os::unix::process::parent_id();
        let endpoint = |pid| crate::pty_proto::Endpoint { addr: "127.0.0.1:1".into(), token: "t".into(), pid, started: 1 };
        crate::pty_proto::write_endpoint(&endpoint(runner)).unwrap();
        let entry = |file: &str, app: Option<u32>| json!({"w": 0, "t": 0, "file": file, "buffer": file, "app": app});
        let files = || read_entries().unwrap().iter().map(|e| e["file"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        // A process that is no cozzle (any more): the app crashed.
        change_entries(|e| e.extend([entry("/running", Some(runner)), entry("/crashed", Some(1)), entry("/quit", None)]))
            .unwrap();
        claim_texts().unwrap();
        let mine: Vec<_> = claimed_texts().into_iter().map(|(file, ..)| file).collect();
        assert_eq!(mine, [PathBuf::from("/crashed"), PathBuf::from("/quit")]);
        clear_restore();
        assert_eq!(files(), ["/running", "/crashed", "/quit"], "shown, but not saved yet");
        forget_texts(|file| file == Path::new("/quit")).unwrap();
        assert_eq!(files(), ["/running", "/quit"]);
        forget_texts(|_| false).unwrap();
        assert_eq!(files(), ["/running"]);
        let _ = fs::remove_dir_all(run);
    }

    #[test]
    fn a_restore_file_that_cannot_be_read_is_never_deleted() {
        let Some(_home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::a_restore_file_that_cannot_be_read_is_never_deleted"
        )) else {
            return;
        };
        let path = restore_path().unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let tab = json!({"kind": "editor", "cwd": "/", "file": "/a"});
        let mut saved = from_json(&json!({"workspaces": [{"root": "/", "tabs": [tab]}]})).unwrap();
        for text in ["{\"version\":1,\"tabs\":[{\"buf", r#"{"version":2,"tabs":[]}"#] {
            fs::write(&path, text).unwrap();
            saved.workspaces[0].tabs[0].restore = Restore::default();
            assert!(change_entries(|entries| entries.clear()).is_err());
            assert!(save_with_restore(&saved).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
            // New unsaved text is kept, and so is the old file.
            saved.workspaces[0].tabs[0].restore.buffer = Some("mine".into());
            save_with_restore(&saved).unwrap();
            assert!(fs::read_to_string(&path).unwrap().contains("mine"));
            assert_eq!(fs::read_to_string(path.with_extension("unreadable.json")).unwrap(), text);
        }
    }

    #[test]
    fn update_restart_restores_output_once() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::update_restart_restores_output_once"
        )) else {
            return;
        };
        save_with_restore(&one_terminal(Some("npm run dev"))).unwrap();
        let restore = home.join(".config/cozzle/restore.json");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&restore).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let tab = &load().unwrap().workspaces[0].tabs[0];
        assert_eq!(tab.restore.scrollback, ["built"]);
        assert_eq!(tab.restore.rerun.as_deref(), Some("npm run dev"));
        clear_restore();
        assert!(!restore.exists());
        assert!(load().unwrap().workspaces[0].tabs[0].restore.is_empty());
    }

    #[test]
    fn replay_file_is_private_and_named_per_tab() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::replay_file_is_private_and_named_per_tab"
        )) else {
            return;
        };
        let path = write_replay(4, "old output").unwrap();
        assert!(path.starts_with(home.join(".config/cozzle/restore")));
        assert!(path.to_string_lossy().ends_with("-4.txt"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "old output");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(path.parent().unwrap()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
    }

    #[test]
    fn broken_session_file_is_ignored() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::broken_session_file_is_ignored"
        )) else {
            return;
        };
        let dir = home.join(".config/cozzle");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("session.json"), "{ not json").unwrap();
        assert!(load().is_none());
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
