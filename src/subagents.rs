//! Claude Code가 띄운 서브에이전트(Agent·Task 도구)의 목록과 진행 기록.
//!
//! - 탭의 Claude Code 프로세스는 `<설정 폴더>/sessions/<pid>.json`에 세션 번호와 작업 폴더를 남긴다.
//! - 서브에이전트 기록: `<설정 폴더>/projects/<폴더>/<세션>/subagents/agent-<id>.jsonl`,
//!   설명·종류·끝났는지는 옆의 `agent-<id>.meta.json`에 있다. 워크플로가 띄운 것은 `subagents/workflows/<이름>/` 아래.
//!   도는 동안에는 기록 없이 설명 파일만 있는 판도 있다(따로 떼어 낸 작업 폴더에서 도는 것도 같은 자리).
//!   설명 파일은 띄울 때와 끝날 때만 고쳐져, 도는지는 탭의 Claude Code 프로세스가 살아 있는지로 본다.
//!
//! - 에이전트 팀의 팀원 중 tmux 창에서 도는 것(`teammateMode` tmux)은
//!   `<설정 폴더>/teams/session-<세션 앞 8자>/config.json`의 `members[].tmuxPaneId`에 창 번호가 있다.
//!   리더가 tmux 밖이면 창은 리더 pid로 이름 붙인 tmux 서버 `claude-swarm-<pid>`에 있다.
//!
//! 기록 파일만 읽는다. 서브에이전트 프로세스를 만들거나 끄지 않는다.
//! Codex 기록에는 하위 에이전트가 따로 남지 않아 Claude Code만 다룬다.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;

use crate::i18n::{tr, tr_args};
use crate::sessions;

/// 끝났다는 표시 없이 이만큼 기록이 멈추면 멈춘 것으로 본다. 긴 빌드 하나를 기다리는 동안은 넘지 않게 넉넉히 잡는다.
const STALE: Duration = Duration::from_secs(10 * 60);
/// 진행 보기가 기록 끝에서 읽는 크기.
const LOG_TAIL: u64 = 512 << 10;
/// 진행 보기에 남기는 항목 수.
const MAX_ENTRIES: usize = 300;
const SUMMARY_CHARS: usize = 160;
/// 도구 결과에서 보이는 줄 수. 나머지는 "+N줄"로 줄인다.
const RESULT_LINES: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Running,
    Done,
    /// 끝났다는 표시 없이 오래 멈췄다. 중간에 꺼졌을 수 있다.
    Stopped,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Running => "실행 중",
            State::Done => "완료",
            State::Stopped => "멈춤",
        }
    }

    /// 화면에 적는 이름. `label`은 `cozzle` CLI로 나가는 값이라 한국어로 둔다.
    pub fn title(self) -> &'static str {
        match self {
            State::Running => tr("agent.subagent.running"),
            State::Done => tr("agent.subagent.done"),
            State::Stopped => tr("agent.subagent.stopped"),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Subagent {
    pub id: String,
    /// 띄울 때 붙인 설명. 없으면 종류.
    pub name: String,
    pub kind: String,
    pub state: State,
    pub started: SystemTime,
    /// 시작부터 끝날 때(도는 중이면 지금)까지.
    pub elapsed: Duration,
    pub path: PathBuf,
    /// tmux 창에서 도는 팀원이면 그 창. 누르면 진행 보기 대신 `tmux attach`로 붙는다.
    pub pane: Option<Pane>,
}

/// 팀원이 도는 tmux 창.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Pane {
    /// `tmux -L`에 줄 서버 이름. 없으면 기본 서버(리더가 tmux 안에서 돌 때)다.
    pub socket: Option<String>,
    /// `%3` 꼴 창 번호.
    pub id: String,
}

impl Pane {
    /// 탭을 다시 쓸 때 맞춰 보는 이름.
    pub fn key(&self) -> String {
        format!("{}{}", self.socket.as_deref().unwrap_or(""), self.id)
    }

    /// 터미널에 넣을 명령. Claude Code가 띄운 서버면 그 창을 골라 붙고,
    /// 사용자 tmux 서버의 창이면 사용자 세션을 흔들지 않게 읽기 전용(`-r`)으로 붙는다.
    pub fn attach_command(&self) -> String {
        let id = self.id.as_str();
        let argv: Vec<&str> = match &self.socket {
            Some(socket) => vec![
                "tmux",
                "-L",
                socket,
                "attach-session",
                "-t",
                id,
                ";",
                "select-pane",
                "-t",
                id,
            ],
            None => vec!["tmux", "attach-session", "-r", "-t", id],
        };
        argv.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ")
    }
}

/// 셸에 그대로 넣어도 되게 작은따옴표로 감싼다.
fn quote(arg: &str) -> String {
    format!("'{}'", arg.replace('\'', r"'\''"))
}

/// 이 터미널의 Claude Code 프로세스가 쓰는 세션 기록 파일.
/// 프로세스가 남긴 세션 정보가 없으면 그 폴더에서 가장 최근 기록으로 어림한다.
pub fn session_file(pid: u32, cwd: &Path) -> Option<PathBuf> {
    sessions::claude_pid_info(pid)
        .and_then(|info| sessions::claude_pid_session(&info, cwd))
        // 프로세스 정보 파일이 없는 판도 있다. cozzle 훅이 적어 둔 기록, 그다음 실행 인자의 세션 번호로 찾는다.
        .or_else(|| crate::agent_state::hook_transcript(pid))
        .or_else(|| {
            let id = sessions::claude_arg_session(&sessions::process_args(pid)?)?;
            sessions::claude_pid_session(&serde_json::json!({ "sessionId": id }), cwd)
        })
    // 폴더의 가장 최근 기록으로 짐작하지 않는다. 같은 폴더에 Claude가 여럿이면 다른 탭의 세션을 가리킨다.
}

/// 그 pid 프로세스가 시작한 시각. 프로세스가 없으면 `None`.
pub fn process_started(pid: u32) -> Option<SystemTime> {
    let out = std::process::Command::new("ps")
        .args(["-o", "etime=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    let secs = parse_etime(&String::from_utf8_lossy(&out.stdout))?;
    SystemTime::now().checked_sub(Duration::from_secs(secs))
}

/// `ps`의 경과 시간 `[[일-]시:]분:초`를 초로.
fn parse_etime(text: &str) -> Option<u64> {
    let text = text.trim();
    let (days, clock) = match text.split_once('-') {
        Some((d, rest)) => (d.parse::<u64>().ok()?, rest),
        None => (0, text),
    };
    let mut secs = 0;
    for part in clock.split(':') {
        secs = secs * 60 + part.parse::<u64>().ok()?;
    }
    Some(days * 86_400 + secs)
}

/// 세션이 띄운 서브에이전트 전부. 먼저 띄운 것이 앞. 설명 파일만 읽어 가볍다.
/// `leader`는 이 세션을 돌리는 살아 있는 Claude Code 프로세스가 시작한 시각이다.
pub fn list(session: &Path, leader: Option<SystemTime>) -> Vec<Subagent> {
    let dir = session.with_extension("").join("subagents");
    let mut files = Vec::new();
    collect(&dir, &mut files);
    // 기록이 아직 없으면 설명 파일 옆, 기록이 생길 자리로 넣는다.
    let mut metas = Vec::new();
    walk(&dir, ".meta.json", &mut metas);
    files.extend(metas.into_iter().filter_map(|meta| {
        let name = meta
            .file_name()?
            .to_string_lossy()
            .replace(".meta.json", ".jsonl");
        Some(meta.with_file_name(name))
    }));
    files.sort();
    files.dedup();
    let now = SystemTime::now();
    let mut agents: Vec<Subagent> = files
        .into_iter()
        .filter_map(|path| read(path, now, leader))
        .collect();
    agents.extend(teammates(session, now));
    agents.sort_by_key(|a| a.started);
    agents
}

/// 한 서브에이전트만 다시 읽는다. 진행 보기가 자주 읽는다.
pub fn agent(path: &Path, leader: Option<SystemTime>) -> Option<Subagent> {
    read(path.to_path_buf(), SystemTime::now(), leader)
}

/// 세션의 팀 설정에서 tmux 창이 살아 있는 팀원.
fn teammates(session: &Path, now: SystemTime) -> Vec<Subagent> {
    let Some(id) = session
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
    else {
        return Vec::new();
    };
    let Some(home) = sessions::home_dir() else {
        return Vec::new();
    };
    let Some(short) = id.get(..8) else {
        return Vec::new();
    };
    let config = sessions::claude_dir(&home)
        .join("teams")
        .join(format!("session-{short}"))
        .join("config.json");
    let Some(team) = fs::read_to_string(&config)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
    else {
        return Vec::new();
    };
    let members = team_panes(&team, &id);
    if members.is_empty() {
        return Vec::new();
    }
    // 리더가 tmux 밖이면 Claude Code가 띄운 서버에, 안이면 사용자 서버에 창이 있다.
    let swarm = team["leadProcess"]["pid"]
        .as_u64()
        .map(|pid| format!("claude-swarm-{pid}"));
    let (socket, live) = match swarm.as_deref().and_then(|s| live_panes(Some(s))) {
        Some(live) => (swarm, live),
        None => (None, live_panes(None).unwrap_or_default()),
    };
    members
        .into_iter()
        .filter(|m| live.contains(&m.pane))
        .map(|m| {
            let started = SystemTime::UNIX_EPOCH + Duration::from_millis(m.joined);
            Subagent {
                id: m.id,
                name: m.name,
                kind: m.kind,
                state: State::Running,
                started,
                elapsed: now.duration_since(started).unwrap_or_default(),
                path: config.clone(),
                pane: Some(Pane {
                    socket: socket.clone(),
                    id: m.pane,
                }),
            }
        })
        .collect()
}

struct Member {
    id: String,
    name: String,
    kind: String,
    pane: String,
    joined: u64,
}

/// 팀 설정에서 tmux 창에 띄운 팀원. 다른 세션의 팀이면 비운다.
fn team_panes(team: &Value, session: &str) -> Vec<Member> {
    if team["leadSessionId"].as_str() != Some(session) {
        return Vec::new();
    }
    team["members"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["backendType"] == "tmux")
        .filter_map(|m| {
            let pane = m["tmuxPaneId"].as_str()?;
            let digits = pane.strip_prefix('%')?;
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let name = m["name"].as_str()?.to_owned();
            Some(Member {
                id: m["agentId"].as_str().unwrap_or(&name).to_owned(),
                kind: m["agentType"].as_str().unwrap_or("teammate").to_owned(),
                pane: pane.to_owned(),
                joined: m["joinedAt"].as_u64().unwrap_or_default(),
                name,
            })
        })
        .collect()
}

/// 그 tmux 서버의 창 번호들. 서버가 없으면 `None`.
fn live_panes(socket: Option<&str>) -> Option<Vec<String>> {
    let mut command = std::process::Command::new("tmux");
    if let Some(socket) = socket {
        command.args(["-L", socket]);
    }
    let out = command
        .args(["list-panes", "-a", "-F", "#{pane_id}"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    Some(
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_owned)
            .collect(),
    )
}

/// 서브에이전트 기록 파일(`agent-*.jsonl`)을 하위 폴더까지 모은다.
pub fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    walk(dir, ".jsonl", out);
}

fn walk(dir: &Path, suffix: &str, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, suffix, out);
        } else if path.file_name().is_some_and(|n| {
            let n = n.to_string_lossy();
            n.starts_with("agent-") && n.ends_with(suffix)
        }) {
            out.push(path);
        }
    }
}

fn read(path: PathBuf, now: SystemTime, leader: Option<SystemTime>) -> Option<Subagent> {
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let meta_path = path.with_extension("meta.json");
    let meta: Value = fs::read_to_string(&meta_path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(Value::Null);
    let meta_file = fs::metadata(&meta_path).ok();
    // 기록이 아직 없으면 설명 파일의 시각을 쓴다.
    let file = fs::metadata(&path).ok().or_else(|| meta_file.clone())?;
    let modified = file.modified().ok()?;
    let started = meta_file
        .as_ref()
        .and_then(|m| m.created().ok())
        .or_else(|| file.created().ok())
        .unwrap_or(modified)
        .min(modified);
    // 띄운 시각이 지금 프로세스보다 늦으면 이 프로세스가 띄운 것이다. 기록이 조용해도 아직 돈다.
    // 초 단위 경과 시간이라 조금 너그럽게 본다.
    let ours = leader.is_some_and(|leader| started + Duration::from_secs(2) >= leader);
    let state = if meta["finished"] == true {
        State::Done
    } else if ours {
        State::Running
    } else if now.duration_since(modified).unwrap_or_default() > STALE {
        State::Stopped
    } else {
        State::Running
    };
    let end = if state == State::Running {
        now
    } else {
        modified
    };
    let kind = meta["agentType"].as_str().unwrap_or("agent").to_owned();
    let name = meta["description"]
        .as_str()
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map_or_else(|| kind.clone(), str::to_owned);
    Some(Subagent {
        id: stem.trim_start_matches("agent-").to_owned(),
        name,
        kind,
        state,
        started,
        elapsed: end.duration_since(started).unwrap_or_default(),
        path,
        pane: None,
    })
}

/// 경과 시간을 짧게. 12초, 3분 5초, 1시간 20분.
pub fn elapsed_label(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    match secs {
        0..60 => format!("{secs}초"),
        60..3_600 => format!("{}분 {}초", secs / 60, secs % 60),
        _ => format!("{}시간 {}분", secs / 3_600, secs % 3_600 / 60),
    }
}

/// 화면에 적는 경과 시간. `elapsed_label`은 CLI로 나가는 값이다.
pub fn elapsed_text(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    let (h, m, s) = (secs / 3_600, secs % 3_600 / 60, secs % 60);
    match secs {
        0..60 => tr_args("agent.elapsed.secs", &[("s", &s)]),
        60..3_600 => tr_args("agent.elapsed.mins", &[("m", &m), ("s", &s)]),
        _ => tr_args("agent.elapsed.hours", &[("h", &h), ("m", &m)]),
    }
}

/// 진행 보기 한 줄.
#[derive(Clone, PartialEq, Debug)]
pub enum Entry {
    /// 서브에이전트가 받은 요청(사용자 메시지).
    Prompt(String),
    /// 서브에이전트의 답.
    Text(String),
    Tool {
        name: String,
        summary: String,
    },
    /// 도구 결과의 앞 몇 줄과 줄인 줄 수.
    Result {
        lines: Vec<String>,
        more: usize,
        failed: bool,
    },
}

/// 서브에이전트 기록의 진행. 맨 앞 요청과 기록 끝부분만 읽는다.
pub fn log(path: &Path) -> Vec<Entry> {
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let len = file.metadata().map_or(0, |m| m.len());
    let start = len.saturating_sub(LOG_TAIL);
    let mut entries = Vec::new();
    if start > 0 {
        // 첫 줄이 처음 받은 요청이다.
        let mut first = String::new();
        BufReader::new(&file).read_line(&mut first).ok();
        if let Ok(value) = serde_json::from_str::<Value>(&first) {
            entries.extend(record_entries(&value));
        }
        entries.push(Entry::Text(tr("agent.subagent.log_truncated").into()));
    }
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(start)).is_ok() {
        file.read_to_end(&mut bytes).ok();
    }
    let text = String::from_utf8_lossy(&bytes);
    // 중간에서 잘린 첫 줄은 버린다.
    let text = if start > 0 {
        text.split_once('\n').map_or("", |(_, rest)| rest)
    } else {
        &text
    };
    let tail: Vec<Entry> = text
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .flat_map(|value| record_entries(&value))
        .collect();
    let skip = tail.len().saturating_sub(MAX_ENTRIES);
    entries.extend(tail.into_iter().skip(skip));
    entries
}

fn record_entries(value: &Value) -> Vec<Entry> {
    let role = value["type"].as_str().unwrap_or_default();
    if role != "user" && role != "assistant" {
        return Vec::new();
    }
    let content = &value["message"]["content"];
    if let Some(text) = content.as_str() {
        return clean(text).map(Entry::Prompt).into_iter().collect();
    }
    let Some(items) = content.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| match item["type"].as_str()? {
            "text" => {
                let text = clean(item["text"].as_str()?)?;
                Some(if role == "user" {
                    Entry::Prompt(text)
                } else {
                    Entry::Text(text)
                })
            }
            "tool_use" => Some(Entry::Tool {
                name: item["name"].as_str()?.to_owned(),
                summary: tool_summary(&item["input"]),
            }),
            "tool_result" => {
                let text = match &item["content"] {
                    Value::String(text) => text.clone(),
                    Value::Array(parts) => parts
                        .iter()
                        .filter_map(|p| p["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("\n"),
                    _ => String::new(),
                };
                let all: Vec<&str> = text.trim().lines().collect();
                Some(Entry::Result {
                    lines: all.iter().take(RESULT_LINES).map(|l| clip(l)).collect(),
                    more: all.len().saturating_sub(RESULT_LINES),
                    failed: item["is_error"] == true,
                })
            }
            _ => None,
        })
        .collect()
}

/// 시스템이 끼워 넣은 `<system-reminder>` 덩어리를 걷어 낸다.
fn clean(text: &str) -> Option<String> {
    let mut rest = text.trim();
    while rest.starts_with("<system-reminder>") {
        rest = rest
            .split_once("</system-reminder>")
            .map_or("", |(_, after)| after)
            .trim_start();
    }
    (!rest.is_empty()).then(|| rest.to_owned())
}

/// 도구 입력에서 사람이 알아볼 한 줄. Claude Code 화면처럼 명령·파일을 설명보다 먼저 쓴다.
fn tool_summary(input: &Value) -> String {
    [
        "command",
        "file_path",
        "path",
        "pattern",
        "url",
        "query",
        "description",
        "prompt",
    ]
    .iter()
    .find_map(|key| input[key].as_str())
    .map(first_line)
    .unwrap_or_default()
}

fn first_line(text: &str) -> String {
    clip(text.trim().lines().next().unwrap_or_default())
}

fn clip(line: &str) -> String {
    let line = line.trim_end();
    let mut out: String = line.chars().take(SUMMARY_CHARS).collect();
    if line.chars().count() > SUMMARY_CHARS {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cozzle-sub-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lists_subagents_with_state() {
        let dir = temp_dir("list");
        let session = dir.join("s1.jsonl");
        fs::write(&session, "").unwrap();
        let subs = dir.join("s1").join("subagents");
        fs::create_dir_all(subs.join("workflows").join("wf")).unwrap();
        fs::write(subs.join("agent-a1.jsonl"), "{}\n").unwrap();
        fs::write(
            subs.join("agent-a1.meta.json"),
            r#"{"agentType":"general-purpose","description":"로그인 버그 찾기","finished":true}"#,
        )
        .unwrap();
        fs::write(subs.join("workflows/wf/agent-a2.jsonl"), "{}\n").unwrap();
        fs::write(
            subs.join("workflows/wf/agent-a2.meta.json"),
            r#"{"agentType":"Explore"}"#,
        )
        .unwrap();
        fs::write(subs.join("other.jsonl"), "{}\n").unwrap();
        let mut agents = list(&session, None);
        fs::remove_dir_all(&dir).unwrap();
        agents.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(agents.len(), 2);
        assert_eq!(agents[0].name, "로그인 버그 찾기");
        assert_eq!(agents[0].state, State::Done);
        assert_eq!(agents[1].name, "Explore");
        assert_eq!(agents[1].state, State::Running);
    }

    #[test]
    fn lists_running_agents_without_transcript() {
        // 따로 떼어 낸 작업 폴더에서 뒤에서 도는 것: 도는 동안 설명 파일만 있다.
        let dir = temp_dir("meta-only");
        let session = dir.join("s1.jsonl");
        fs::write(&session, "").unwrap();
        let subs = dir.join("s1").join("subagents");
        fs::create_dir_all(&subs).unwrap();
        let before = SystemTime::now() - Duration::from_secs(60);
        fs::write(
            subs.join("agent-a1.meta.json"),
            r#"{"agentType":"general-purpose","description":"사이드바 고치기","spawnedWithWorktree":true,"worktreePath":"/tmp/wt/agent-a1","requestShape":"background"}"#,
        )
        .unwrap();
        fs::write(
            subs.join("agent-a2.meta.json"),
            r#"{"agentType":"general-purpose","description":"끝난 것","finished":true}"#,
        )
        .unwrap();
        let mut agents = list(&session, Some(before));
        agents.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(agents.len(), 2);
        assert_eq!(agents[0].name, "사이드바 고치기");
        assert_eq!(agents[0].state, State::Running);
        assert_eq!(agents[0].path, subs.join("agent-a1.jsonl"));
        assert_eq!(agents[1].state, State::Done);
        // 기록이 생겨도 한 줄로 센다.
        fs::write(subs.join("agent-a1.jsonl"), "{}\n").unwrap();
        let again = list(&session, Some(before));
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(again.len(), 2);
    }

    #[test]
    fn quiet_agents_run_while_leader_lives() {
        let dir = temp_dir("quiet");
        let path = dir.join("agent-a1.jsonl");
        fs::write(&path, "{}\n").unwrap();
        fs::write(dir.join("agent-a1.meta.json"), r#"{"agentType":"Explore"}"#).unwrap();
        let later = SystemTime::now() + STALE + Duration::from_secs(60);
        let live = read(
            path.clone(),
            later,
            Some(SystemTime::now() - Duration::from_secs(60)),
        );
        // 이어 연 세션: 지금 프로세스보다 먼저 띄운 것은 기록이 멈추면 멈춘 것이다.
        let resumed = read(path.clone(), later, Some(later));
        let gone = read(path, later, None);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(live.unwrap().state, State::Running);
        assert_eq!(resumed.unwrap().state, State::Stopped);
        assert_eq!(gone.unwrap().state, State::Stopped);
    }

    #[test]
    fn parses_etime() {
        assert_eq!(parse_etime(" 05:07\n"), Some(307));
        assert_eq!(parse_etime("01:00:00"), Some(3_600));
        assert_eq!(parse_etime("2-00:00:01"), Some(172_801));
        assert_eq!(parse_etime(""), None);
    }

    #[test]
    fn reads_progress() {
        let dir = temp_dir("log");
        let path = dir.join("agent-a1.jsonl");
        let lines = [
            r#"{"type":"user","message":{"content":"<system-reminder>x</system-reminder>\n설정 화면 고쳐줘"}}"#,
            r#"{"type":"attachment"}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"..."},{"type":"tool_use","name":"Bash","input":{"command":"cargo test\n--all","description":"테스트 실행"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"ok\n2\n3\n4\n5","is_error":false}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":[{"type":"text","text":"실패"}],"is_error":true}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"다 고쳤다"}]}}"#,
        ];
        fs::write(&path, lines.join("\n")).unwrap();
        let entries = log(&path);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            entries,
            vec![
                Entry::Prompt("설정 화면 고쳐줘".into()),
                Entry::Tool {
                    name: "Bash".into(),
                    summary: "cargo test".into()
                },
                Entry::Result {
                    lines: vec!["ok".into(), "2".into(), "3".into()],
                    more: 2,
                    failed: false
                },
                Entry::Result {
                    lines: vec!["실패".into()],
                    more: 0,
                    failed: true
                },
                Entry::Text("다 고쳤다".into()),
            ]
        );
    }

    #[test]
    fn finds_tmux_teammates() {
        let team: Value = serde_json::from_str(
            r#"{"leadSessionId":"s1","members":[
                {"name":"team-lead","tmuxPaneId":"leader","backendType":"in-process"},
                {"agentId":"a@t","name":"a","agentType":"Explore","tmuxPaneId":"%2","backendType":"tmux","joinedAt":5},
                {"name":"bad","tmuxPaneId":"%2;rm","backendType":"tmux"}]}"#,
        )
        .unwrap();
        let members = team_panes(&team, "s1");
        assert_eq!(members.len(), 1);
        assert_eq!(
            (members[0].pane.as_str(), members[0].kind.as_str()),
            ("%2", "Explore")
        );
        assert!(team_panes(&team, "other").is_empty());
        let pane = Pane {
            socket: Some("claude-swarm-7".into()),
            id: "%2".into(),
        };
        assert_eq!(
            pane.attach_command(),
            "'tmux' '-L' 'claude-swarm-7' 'attach-session' '-t' '%2' ';' 'select-pane' '-t' '%2'"
        );
        let user = Pane {
            socket: None,
            id: "%2".into(),
        };
        assert_eq!(
            user.attach_command(),
            "'tmux' 'attach-session' '-r' '-t' '%2'"
        );
        assert_eq!(quote("it's"), r"'it'\''s'");
    }

    #[test]
    fn labels_elapsed() {
        assert_eq!(elapsed_label(Duration::from_secs(12)), "12초");
        assert_eq!(elapsed_label(Duration::from_secs(185)), "3분 5초");
        assert_eq!(elapsed_label(Duration::from_secs(4_800)), "1시간 20분");
    }
}
