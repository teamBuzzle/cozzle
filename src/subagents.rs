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
//! - 서브에이전트가 띄운 서브에이전트는 설명 파일의 `parentAgentId`·`spawnDepth`로 부모 아래에 둔다.
//!
//! Codex: 하위 에이전트(`spawn_agent`)는 따로 된 세션 기록(`rollout-*.jsonl`)에 남는다.
//! 첫 줄 `session_meta`의 `source.subagent.thread_spawn.parent_thread_id`가 띄운 쪽 세션 번호다.
//!
//! State comes from explicit signals only, in this order (`resolve`):
//! 1. the transcript's last turn: an interruption is Cancelled, an API error is Failed;
//! 2. the `SubagentStop` hook mark, the description file's `finished` (`stoppedByUser` is Cancelled),
//!    or the transcript's own end record (a `SubagentStop` hook line or an `end_turn` reply) is Done,
//!    unless turns were written after the mark (the subagent was sent more work);
//! 3. otherwise it is Running only while the agent process that owns it is alive and it is really
//!    working. One that ends with the tab's turn works while that turn is active. For one that can
//!    outlive it (background, or started by another subagent) the turn proves nothing: it wrote its
//!    transcript within `QUIET_LIMIT`, or it waits on a tool call or background job of its own.
//!    Else it is Unknown. So is one cut off while it waited for the model: its last record is the
//!    request, and `MODEL_LIMIT` later the one that started it still got answers of its own.
//!
//! A quiet transcript is never taken as finished. Codex uses the turn events of the rollout
//! (`task_started`, `task_complete`, `turn_aborted`, `error`) the same way.
//!
//! Other agents: `other`.
//!
//! 기록 파일만 읽는다. 서브에이전트 프로세스를 만들거나 끄지 않는다.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;

use crate::agent_files::Homes;

use crate::i18n::{tr, tr_args};
use crate::sessions;

mod other;
pub use other::changing_file;

/// 진행 보기가 기록 끝에서 읽는 크기.
const LOG_TAIL: u64 = 512 << 10;
/// 진행 보기에 남기는 항목 수. 긴 실행은 끝 쪽만 보인다.
const MAX_ENTRIES: usize = 400;
const SUMMARY_CHARS: usize = 160;
/// 도구 결과에서 보이는 줄 수. 나머지는 "+N줄"로 줄인다.
const RESULT_LINES: usize = 3;
/// `ps`의 시작 시각은 초 단위다. 세션 기록 첫 줄 시각과 견줄 때 이만큼 너그럽게 본다.
const START_SLACK: Duration = Duration::from_secs(2);
/// Codex 하위 에이전트 기록은 띄운 쪽 세션보다 늦게 생긴다. 그보다 이만큼 앞서 고친 기록은 열어 보지 않는다.
const CODEX_SCAN_SLACK: Duration = Duration::from_secs(60);
/// How long a subagent that can outlive its tab's turn may stay quiet and still count as working.
/// A tool call writes nothing until it returns and can take longer (`Tail::calling`), and so can a
/// background job (`Tail::pending`); neither has a limit.
const QUIET_LIMIT: Duration = Duration::from_secs(10 * 60);
/// How long a subagent may wait for the model while its parent gets answers. A request times out after
/// 10 minutes, so this leaves room for retries. Without an answer to the parent nothing is decided: the
/// computer may be offline or asleep. A tool may run for hours and has no limit.
const MODEL_LIMIT: Duration = Duration::from_secs(30 * 60);

/// The live agent process of a tab, which owns the subagents of its session.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Leader {
    pub start: SystemTime,
    /// Its turn is active (working or waiting on the user). A foreground subagent works only then.
    pub turn: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Running,
    /// A permission request or question of this subagent waits for the user. Set by the app
    /// (`shown`) from its pending requests; the records do not say it.
    Waiting,
    Done,
    /// Ended on an error.
    Failed,
    /// Interrupted or stopped by the user.
    Cancelled,
    /// No finish record, and the agent process that owned it is gone or cannot be found.
    Unknown,
}

impl State {
    /// The value in `cozzle agents` output.
    pub fn label(self) -> &'static str {
        match self {
            State::Running => "running",
            State::Waiting => "waiting",
            State::Done => "done",
            State::Failed => "failed",
            State::Cancelled => "cancelled",
            State::Unknown => "unknown",
        }
    }

    /// The name on screen.
    pub fn title(self) -> &'static str {
        match self {
            State::Running => tr("agent.state.busy"),
            State::Waiting => tr("agent.state.waiting"),
            State::Done => tr("agent.subagent.done"),
            State::Failed => tr("agent.subagent.failed"),
            State::Cancelled => tr("agent.subagent.cancelled"),
            State::Unknown => tr("agent.subagent.unknown"),
        }
    }

    /// Still working (or waiting on the user), so its row stays and its time keeps counting.
    pub fn active(self) -> bool {
        matches!(self, State::Running | State::Waiting)
    }

    /// Ended with a record that says so. `Unknown` is neither active nor ended.
    pub fn ended(self) -> bool {
        matches!(self, State::Done | State::Failed | State::Cancelled)
    }

    /// What the user sees: a running subagent with a pending request (`waiting` holds ids) is waiting.
    pub fn shown(self, id: &str, waiting: &HashSet<String>) -> State {
        if self == State::Running && waiting.contains(id) {
            State::Waiting
        } else {
            self
        }
    }
}

/// One tooltip line for a row: what the state means and when it ended.
pub fn state_tip(agent: &Subagent, state: State, now: SystemTime) -> String {
    let took = elapsed_text(agent.elapsed);
    let ago = elapsed_text(
        now.duration_since(agent.started + agent.elapsed)
            .unwrap_or_default(),
    );
    let key = match state {
        State::Running => "agent.subagent.tip.running",
        State::Waiting => "agent.subagent.tip.waiting",
        State::Done => "agent.subagent.tip.done",
        State::Failed => "agent.subagent.tip.failed",
        State::Cancelled => "agent.subagent.tip.cancelled",
        State::Unknown => "agent.subagent.tip.unknown",
    };
    tr_args(key, &[("t", &took), ("ago", &ago)])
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
    /// 이것을 띄운 서브에이전트의 `id`. 세션이 바로 띄웠으면 `None`.
    pub parent: Option<String>,
    /// 세션이 바로 띄운 것이 1.
    pub depth: u32,
}

/// 팀원이 도는 tmux 창.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Pane {
    /// `tmux -L`에 줄 서버 이름. 없으면 기본 서버(리더가 tmux 안에서 돌 때)다.
    pub socket: Option<String>,
    /// `%3` 꼴 창 번호.
    pub id: String,
}

/// `Pane::socket` of a teammate's cozzle tab. It is the socket name that `tmux_shim` gives programs.
const COZZLE_TABS: &str = "cozzle";

impl Pane {
    /// The pane of a teammate that runs in cozzle terminal tab `tab` (`tmux_shim`).
    pub fn of_tab(tab: usize) -> Self {
        Self { socket: Some(COZZLE_TABS.to_owned()), id: format!("%{tab}") }
    }

    /// The cozzle terminal tab this pane is (`of_tab`). None: a pane of a real tmux.
    pub fn tab(&self) -> Option<usize> {
        self.socket.as_deref().filter(|s| *s == COZZLE_TABS)?;
        self.id.strip_prefix('%')?.parse().ok()
    }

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

use sessions::shell_quote as quote;
use sessions::newest_claim;

/// The session record of the agent (`agent_cli` id) in front of a terminal. Codex keeps its record
/// open; the other agents' hooks report the session id.
pub fn tab_session(agent: &str, pid: u32, cwd: &Path) -> Option<PathBuf> {
    match agent {
        crate::agent_cli::CLAUDE => session_file(pid, cwd),
        crate::agent_cli::CODEX => sessions::codex_pid_session(pid),
        _ => other::session(&Homes::new()?, agent, &crate::agent_state::hook_session(pid)?, cwd),
    }
}

/// 이 터미널의 Claude Code 프로세스가 쓰는 세션 기록 파일.
pub fn session_file(pid: u32, cwd: &Path) -> Option<PathBuf> {
    match known_session(pid, cwd) {
        // Another process resumed with the same id may own it; then this tab has no session.
        Some(path) => path
            .file_stem()
            .is_some_and(|id| owns_session(pid, &id.to_string_lossy()))
            .then_some(path),
        None => session_by_start(pid, cwd),
    }
}

/// Whether the Claude Code process `pid` owns session `id`. Several live processes can report one
/// session (the same `--resume` id typed in several terminals, by pid file, hook record or
/// arguments); only the one started last owns it, so the others list no subagents and resume nothing.
pub fn owns_session(pid: u32, id: &str) -> bool {
    newest_claim(pid, id, &session_claims())
}

/// `owns_session` by the last look at the processes, without a new one: at a quit the window must not wait for
/// `ps`. While Claude Code runs in a tab, `disowned` looks every few seconds. A process that was not there yet
/// keeps its session.
pub fn owned_when_last_seen(pid: u32, id: &str) -> bool {
    let last = CLAIMS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let claims = last.as_ref().map(|(_, claims)| claims.as_slice()).unwrap_or_default();
    newest_claim(pid, id, claims)
}

/// Whether a newer live Claude Code process owns the session that `pid` reports, so this one's
/// tab must take no state, notification, edit or usage from that shared session.
pub fn disowned(pid: u32) -> bool {
    let claims = session_claims();
    claims
        .iter()
        .find(|(p, ..)| *p == pid)
        .is_some_and(|(_, _, id)| !newest_claim(pid, id, &claims))
}

/// (pid, start, session id) of each live Claude Code process.
type Claims = Vec<(u32, SystemTime, String)>;

/// The last look of `session_claims`. Never locked while a program runs, so that the window can read it.
static CLAIMS: std::sync::Mutex<Option<(std::time::Instant, Claims)>> = std::sync::Mutex::new(None);

/// Live Claude Code processes and the session each reports: its pid file (with `startedAt`), else
/// the cozzle hook record, else `--resume`/`--session-id` in its arguments. One `ps` per
/// `FRESH`, shared by every tab.
fn session_claims() -> Claims {
    const FRESH: Duration = Duration::from_secs(2);
    /// Whoever comes while another one looks waits for what that one finds.
    static LOOKING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let last = || CLAIMS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let _looking = LOOKING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((at, claims)) = last().as_ref()
        && at.elapsed() < FRESH
    {
        return claims.clone();
    }
    let Ok(out) = crate::background::command("ps")
        .args(["-A", "-o", "pid=,etime=,args="])
        .output()
    else {
        return Vec::new();
    };
    let now = SystemTime::now();
    let claims: Vec<_> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let pid: u32 = words.next()?.parse().ok()?;
            let etime = parse_etime(words.next()?)?;
            let args: Vec<String> = words.map(str::to_owned).collect();
            if sessions::agent_of_word(args.first()?) != Some(sessions::Agent::Claude) {
                return None;
            }
            let info = sessions::claude_pid_info(pid);
            let id = info
                .as_ref()
                .and_then(|i| i["sessionId"].as_str().map(str::to_owned))
                .or_else(|| {
                    let path = crate::agent_state::hook_transcript(pid)?;
                    Some(path.file_stem()?.to_string_lossy().into_owned())
                })
                .or_else(|| sessions::claude_arg_session(&args))?;
            // The pid file's millisecond start orders processes started in the same second.
            let start = info
                .and_then(|i| i["startedAt"].as_u64())
                .map(|ms| SystemTime::UNIX_EPOCH + Duration::from_millis(ms))
                .or_else(|| now.checked_sub(Duration::from_secs(etime)))?;
            Some((pid, start, id))
        })
        .collect();
    *last() = Some((std::time::Instant::now(), claims.clone()));
    claims
}

/// 프로세스가 남긴 표시로 찾은 세션 기록.
fn known_session(pid: u32, cwd: &Path) -> Option<PathBuf> {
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

/// 표시를 남기지 않은 Claude Code(0.5.0 전에 띄운 것 등)의 세션: 그 폴더 기록 중 첫 줄 시각이
/// 이 프로세스가 시작한 뒤이고, 그 사이에 같은 폴더의 다른 Claude Code가 시작하지 않은 것.
/// 그런 기록이 꼭 하나일 때만 고른다. 다른 프로세스가 쓰는 것으로 알려진 기록은 빼서 두 탭이 한 세션을 갖지 않게 한다.
// ponytail: 찾을 때마다 `ps`·`lsof`를 한 번씩 부른다. 표시 없는 탭이 많아 느려지면 pid별로 기억해 둔다.
fn session_by_start(pid: u32, cwd: &Path) -> Option<PathBuf> {
    let home = sessions::home_dir()?;
    let claude = sessions::claude_dir(&home);
    let dir = sessions::claude_project_dir(&claude, cwd);
    let mut same: Vec<(u32, SystemTime)> = claude_processes()
        .into_iter()
        .filter(|(_, _, c)| {
            c.as_deref()
                .is_some_and(|c| sessions::claude_project_dir(&claude, c) == dir)
        })
        .map(|(p, start, _)| (p, start))
        .collect();
    if !same.iter().any(|(p, _)| *p == pid) {
        same.push((pid, process_started(pid)?));
    }
    let claimed: Vec<PathBuf> = same
        .iter()
        .filter(|(p, _)| *p != pid)
        .filter_map(|(p, _)| known_session(*p, cwd))
        .collect();
    let files = sessions::claude_session_starts(cwd)
        .into_iter()
        .filter(|(_, path)| !claimed.contains(path))
        .collect();
    pick_by_start(pid, &same, files)
}

/// `files`(첫 줄 시각, 기록) 중 `pid`가 띄운 것으로 가릴 수 있는 기록. 꼭 하나일 때만.
fn pick_by_start(
    pid: u32,
    procs: &[(u32, SystemTime)],
    files: Vec<(SystemTime, PathBuf)>,
) -> Option<PathBuf> {
    let mut ours = files
        .into_iter()
        .filter(|(at, _)| owner(procs, *at) == Some(pid));
    let (_, path) = ours.next()?;
    ours.next().is_none().then_some(path)
}

/// `at`에 처음 쓰인 기록을 띄웠을 프로세스: 그보다 앞서 시작한 것 중 가장 늦은 것.
/// 시작 시각이 서로 가까워 가릴 수 없으면 `None`.
fn owner(procs: &[(u32, SystemTime)], at: SystemTime) -> Option<u32> {
    let mut before: Vec<&(u32, SystemTime)> = procs
        .iter()
        .filter(|(_, start)| *start <= at + START_SLACK)
        .collect();
    before.sort_by_key(|(_, start)| std::cmp::Reverse(*start));
    match before.as_slice() {
        [first, second, ..] if first.1 <= second.1 + START_SLACK => None,
        [first, ..] => Some(first.0),
        [] => None,
    }
}

/// 지금 도는 Claude Code 프로세스들: (pid, 시작 시각, 작업 폴더).
fn claude_processes() -> Vec<(u32, SystemTime, Option<PathBuf>)> {
    let Ok(out) = crate::background::command("ps")
        .args(["-A", "-o", "pid=,etime=,comm="])
        .output()
    else {
        return Vec::new();
    };
    let now = SystemTime::now();
    let procs: Vec<(u32, SystemTime)> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let pid = words.next()?.parse().ok()?;
            let etime = parse_etime(words.next()?)?;
            let comm = words.collect::<Vec<_>>().join(" ");
            if sessions::agent_of_word(&comm) != Some(sessions::Agent::Claude) {
                return None;
            }
            Some((pid, now.checked_sub(Duration::from_secs(etime))?))
        })
        .collect();
    let pids: Vec<u32> = procs.iter().map(|(p, _)| *p).collect();
    let cwds = process_cwds(&pids);
    procs
        .into_iter()
        .map(|(pid, start)| {
            let cwd = cwds.iter().find(|(p, _)| *p == pid).map(|(_, c)| c.clone());
            (pid, start, cwd)
        })
        .collect()
}

/// 프로세스들의 작업 폴더. Linux는 `/proc`, 그 밖은 `lsof`.
fn process_cwds(pids: &[u32]) -> Vec<(u32, PathBuf)> {
    if pids.is_empty() {
        return Vec::new();
    }
    if cfg!(target_os = "linux") {
        return pids
            .iter()
            .filter_map(|p| Some((*p, fs::read_link(format!("/proc/{p}/cwd")).ok()?)))
            .collect();
    }
    let list = pids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    crate::background::command("lsof")
        .args(["-n", "-P", "-a", "-d", "cwd", "-p", &list, "-Fpn"])
        .output()
        .map(|o| parse_lsof_cwds(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

/// `lsof -Fpn` 출력: `p<pid>` 줄 다음에 그 프로세스의 `n<경로>` 줄.
fn parse_lsof_cwds(text: &str) -> Vec<(u32, PathBuf)> {
    let mut pid = None;
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(p) = line.strip_prefix('p') {
            pid = p.parse().ok();
        } else if let (Some(p), Some(n)) = (pid, line.strip_prefix('n')) {
            out.push((p, PathBuf::from(n)));
        }
    }
    out
}

/// 그 pid 프로세스가 시작한 시각. 프로세스가 없으면 `None`.
pub fn process_started(pid: u32) -> Option<SystemTime> {
    process_starts(&[pid]).remove(&pid)
}

/// The start time of a tab's agent process in a `process_starts` snapshot; `None` when it is gone.
/// Windows has no `ps`: the process the terminal reports counts as alive from the beginning.
pub fn leader_start(starts: &HashMap<u32, SystemTime>, pid: u32) -> Option<SystemTime> {
    starts
        .get(&pid)
        .copied()
        .or(cfg!(windows).then_some(SystemTime::UNIX_EPOCH))
}

/// Start times of the live processes among `pids`, from one `ps` call.
pub fn process_starts(pids: &[u32]) -> HashMap<u32, SystemTime> {
    if pids.is_empty() {
        return HashMap::new();
    }
    let list = pids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let Ok(out) = crate::background::command("ps")
        .args(["-o", "pid=,etime=", "-p", &list])
        .output()
    else {
        return HashMap::new();
    };
    let now = SystemTime::now();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let (pid, etime) = line.trim().split_once(char::is_whitespace)?;
            let start = now.checked_sub(Duration::from_secs(parse_etime(etime)?))?;
            Some((pid.parse().ok()?, start))
        })
        .collect()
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

/// 세션이 띄운 서브에이전트 전부. 먼저 띄운 것이 앞이고, 서브에이전트가 띄운 것은 부모 바로 뒤에 온다.
/// `leader` is the live Claude Code or Codex process running this session.
/// `session`이 Codex 세션 기록(`rollout-*.jsonl`)이면 Codex 하위 에이전트를 찾는다.
pub fn list(session: &Path, leader: Option<Leader>) -> Vec<Subagent> {
    let others = Homes::new().and_then(|homes| other::list(&homes, session, leader));
    let mut agents = if let Some(agents) = others {
        agents
    } else if sessions::is_rollout(session) {
        codex_list(session, leader)
    } else {
        claude_list(session, leader)
    };
    agents.sort_by_key(|a| a.started);
    tree_order(agents)
}

/// Claude Code 세션의 서브에이전트. 설명 파일만 읽어 가볍다.
fn claude_list(session: &Path, leader: Option<Leader>) -> Vec<Subagent> {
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
    agents
}

/// 부모 바로 뒤에 그 자식들이 오게 늘어놓는다. 같은 부모끼리는 지금 순서를 지킨다.
/// 부모가 목록에 없으면 맨 위 단계로 둔다.
fn tree_order(agents: Vec<Subagent>) -> Vec<Subagent> {
    let n = agents.len();
    let ids: HashSet<&str> = agents.iter().map(|a| a.id.as_str()).collect();
    let mut stack: Vec<usize> = (0..n)
        .rev()
        .filter(|&i| {
            agents[i]
                .parent
                .as_deref()
                .is_none_or(|p| !ids.contains(p) || p == agents[i].id)
        })
        .collect();
    let mut seen = vec![false; n];
    let mut order = Vec::with_capacity(n);
    while let Some(i) = stack.pop() {
        if std::mem::replace(&mut seen[i], true) {
            continue;
        }
        order.push(i);
        let id = agents[i].id.as_str();
        stack.extend(
            (0..n)
                .rev()
                .filter(|&j| !seen[j] && agents[j].parent.as_deref() == Some(id)),
        );
    }
    // 서로를 부모로 가리키는 고리도 빠뜨리지 않는다.
    order.extend((0..n).filter(|&i| !seen[i]));
    let mut slots: Vec<Option<Subagent>> = agents.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| slots[i].take()).collect()
}

/// 진행 보기가 읽어도 되는 기록인지. 탭이 든 경로는 믿지 않고 이 꼴만 받는다:
/// Claude Code `<설정 폴더>/projects/**/subagents/**/agent-*.jsonl`, Codex `<Codex 폴더>/sessions/**/rollout-*.jsonl`.
/// `..`는 거절하고, 심볼릭 링크를 풀어 그 폴더 밖이면 거절한다.
pub fn readable(path: &Path) -> bool {
    let Some(home) = sessions::home_dir() else {
        return false;
    };
    if Homes::new().is_some_and(|homes| other::readable(&homes, path)) {
        return true;
    }
    readable_in(
        path,
        &sessions::claude_dir(&home).join("projects"),
        &sessions::codex_dir(&home).join("sessions"),
    )
}

fn readable_in(path: &Path, projects: &Path, codex: &Path) -> bool {
    use std::path::Component;
    if path.components().any(|c| c == Component::ParentDir) {
        return false;
    }
    // 도는 동안에는 기록 없이 설명 파일만 있을 수 있어, 없으면 폴더를 풀어 이름을 붙인다.
    let real = dunce::canonicalize(path)
        .ok()
        .or_else(|| Some(dunce::canonicalize(path.parent()?).ok()?.join(path.file_name()?)));
    let Some(real) = real else { return false };
    let name = real
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let under = |root: &Path| {
        dunce::canonicalize(root)
            .ok()
            .and_then(|root| real.strip_prefix(root).ok().map(Path::to_path_buf))
    };
    if let Some(rest) = under(projects) {
        return name.starts_with("agent-")
            && name.ends_with(".jsonl")
            && rest.components().any(|c| c.as_os_str() == "subagents");
    }
    under(codex).is_some() && sessions::is_rollout(&real)
}

/// 한 서브에이전트만 다시 읽는다. 진행 보기가 자주 읽는다.
pub fn agent(path: &Path, leader: Option<Leader>) -> Option<Subagent> {
    if let Some(homes) = Homes::new().filter(|homes| other::is_record(homes, path)) {
        return other::agent(&homes, path, leader);
    }
    if sessions::is_rollout(path) {
        return read_codex(path, SystemTime::now(), leader);
    }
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
                parent: None,
                depth: 1,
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
    let mut command = crate::background::command("tmux");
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

fn read(path: PathBuf, now: SystemTime, leader: Option<Leader>) -> Option<Subagent> {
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
    let id = stem.trim_start_matches("agent-");
    let background = meta["requestShape"] == "background";
    let nested = meta["spawnDepth"].as_u64() > Some(1);
    let tail = transcript_tail(&path);
    let state = resolve(&Signals {
        finished: meta["finished"] == true,
        stopped_by_user: meta["stoppedByUser"] == true,
        meta_at: meta_file.as_ref().and_then(|m| m.modified().ok()),
        hook_stop: hook_stopped(id),
        tail,
        owned: owned(leader.map(|l| l.start), started, modified),
        turn: leader.is_some_and(|l| l.turn),
        outlives_turn: background || nested,
        quiet: now.duration_since(modified).unwrap_or_default() > QUIET_LIMIT,
        cut_off: cut_off(&path, meta["parentAgentId"].as_str(), &tail),
    });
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
        parent: meta["parentAgentId"]
            .as_str()
            .filter(|p| !p.is_empty())
            .map(str::to_owned),
        depth: meta["spawnDepth"]
            .as_u64()
            .and_then(|d| u32::try_from(d).ok())
            .unwrap_or(1)
            .max(1),
    })
}

/// 끝을 찾으려고 기록 끝에서 읽기 시작하는 양. 대화 줄이 없으면(큰 API 요청 원문 줄) 두 배씩 넓힌다.
const DONE_TAIL: u64 = 256 << 10;
const DONE_TAIL_MAX: u64 = 64 << 20;

/// What the end of a transcript says about its last turn.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum End {
    /// No end record: still in a turn, or cut off without a trace.
    #[default]
    Open,
    Finished,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct Tail {
    end: End,
    /// Background work (shell, agent, monitor) it started has not reported back.
    pending: bool,
    /// A tool call of its last reply has no result yet, so the tool still runs.
    calling: bool,
    /// The last turn's input went to the model, which has written nothing since. The request record
    /// comes after the results of all tools, so none is running.
    asked: bool,
    /// When the model last answered.
    answered: Option<SystemTime>,
    /// When the last turn line was written. A finish mark older than this is stale.
    last_turn: Option<SystemTime>,
}

/// Everything that decides a Claude Code subagent's state.
struct Signals {
    /// The description file's `finished` and `stoppedByUser`, and when that file was written.
    finished: bool,
    stopped_by_user: bool,
    meta_at: Option<SystemTime>,
    /// When the `SubagentStop` hook reported this subagent.
    hook_stop: Option<SystemTime>,
    tail: Tail,
    /// The live agent process of the tab started it or wrote to it.
    owned: bool,
    /// The tab's turn is active.
    turn: bool,
    /// It can keep working after the tab's turn ended: a background subagent, or one started by
    /// another subagent. A foreground one ends with the turn.
    outlives_turn: bool,
    /// Its transcript was not written for `QUIET_LIMIT`.
    quiet: bool,
    /// See `cut_off`.
    cut_off: bool,
}

/// The state, from explicit signals only. Without one, a subagent runs while its owner lives and
/// it is really working (`working`), and is unknown otherwise; a quiet transcript never counts as finished.
fn resolve(s: &Signals) -> State {
    // A mark written before the last turn is from an earlier run of the same subagent.
    let fresh = |at: Option<SystemTime>| {
        at.is_some_and(|at| s.tail.last_turn.is_none_or(|turn| turn <= at + START_SLACK))
    };
    match s.tail.end {
        End::Failed => return State::Failed,
        End::Cancelled => return State::Cancelled,
        End::Finished | End::Open => {}
    }
    let meta = fresh(s.meta_at);
    if s.stopped_by_user && meta {
        return State::Cancelled;
    }
    // The hook also fires when a subagent pauses for its own background work.
    let hook = fresh(s.hook_stop) && !s.tail.pending;
    if hook || (s.finished && meta) || s.tail.end == End::Finished {
        State::Done
    } else if s.owned && !s.cut_off && working(s.turn, s.outlives_turn, s.quiet, s.tail.pending || s.tail.calling) {
        State::Running
    } else {
        State::Unknown
    }
}

/// Whether an unfinished subagent is working now. One that ends with the tab's turn works during it.
/// For one that can outlive the turn, an active turn proves nothing: the tab goes on for hours after
/// such a subagent died. It has to have written lately or wait (`waits`) on work of its own.
fn working(turn: bool, outlives_turn: bool, quiet: bool, waits: bool) -> bool {
    if outlives_turn { !quiet || waits } else { turn }
}

/// Whether the subagent at `path` was cut off in the middle of a request: it waits for the model, and the
/// agent that started it (`parent`, or the session) got an answer `MODEL_LIMIT` or more after that request.
fn cut_off(path: &Path, parent: Option<&str>, tail: &Tail) -> bool {
    let Some(asked) = tail.last_turn.filter(|_| tail.asked) else {
        return false;
    };
    let parent = match parent.filter(|id| !id.is_empty()) {
        Some(id) if sessions::safe_id(id) => path.with_file_name(format!("agent-{id}.jsonl")),
        Some(_) => return false,
        // `<session>/subagents/…` sits next to `<session>.jsonl`.
        None => match path.ancestors().find(|p| p.ends_with("subagents")).and_then(Path::parent) {
            Some(session) => session.with_extension("jsonl"),
            None => return false,
        },
    };
    transcript_tail(&parent).answered.is_some_and(|at| at > asked + MODEL_LIMIT)
}

/// Whether the tab's live agent process (started at `leader`) owns this subagent: it started
/// after the process did, or the process wrote to it (a subagent of a resumed session that got more work).
/// `ps` start times are whole seconds, hence the slack.
fn owned(leader: Option<SystemTime>, started: SystemTime, modified: SystemTime) -> bool {
    leader.is_some_and(|leader| started + START_SLACK >= leader || modified > leader + START_SLACK)
}

/// When the `SubagentStop` hook (Claude Code 2.1.311+) reported this subagent.
fn hook_stopped(id: &str) -> Option<SystemTime> {
    if !sessions::safe_id(id) {
        return None;
    }
    let mark =
        sessions::statusline_dir()?.join(format!("sub-{id}.{}", crate::agent_state::SUB_DONE_EXT));
    fs::metadata(mark).ok()?.modified().ok()
}

/// The end of the transcript, read once per file version: every listed subagent is polled.
fn transcript_tail(path: &Path) -> Tail {
    static TAILS: sessions::VersionCache<Tail> = sessions::VersionCache::new();
    let Ok(meta) = fs::metadata(path) else {
        return Tail::default();
    };
    TAILS.get(path, &meta, || read_tail(path))
}

/// Widens the tail until it holds a turn line; one API request line can be larger than the first read.
fn read_tail(path: &Path) -> Tail {
    let mut max = DONE_TAIL;
    loop {
        let lines = tail_lines(path, max);
        let len = fs::metadata(path).map_or(0, |m| m.len());
        if lines.iter().any(is_turn) || max >= DONE_TAIL_MAX || max >= len {
            return tail_of(&lines);
        }
        max *= 2;
    }
}

fn is_turn(v: &Value) -> bool {
    matches!(v["type"].as_str(), Some("user" | "assistant"))
}

/// Reads the end records. The last turn line decides:
/// - `[Request interrupted by user…]` is Cancelled, an API error reply is Failed;
/// - a `SubagentStop` hook line after it, or an `end_turn` reply, is Finished once every
///   background job it started has reported back (it is woken again for those);
/// - anything else is Open. A reply written in pieces has no `stop_reason`, and a subagent can
///   end on a tool result, so neither says "finished" by itself.
fn tail_of(lines: &[Value]) -> Tail {
    let Some(at) = lines.iter().rposition(is_turn) else {
        return Tail::default();
    };
    let last = &lines[at];
    let pending = background_pending(lines);
    let stop_record = lines[at + 1..]
        .iter()
        .any(|v| v["attachment"]["hookEvent"] == "SubagentStop");
    let end_turn = last["type"] == "assistant" && last["message"]["stop_reason"] == "end_turn";
    let end = if last["type"] == "user"
        && content_text(&last["message"]["content"])
            .trim_start()
            .starts_with("[Request interrupted by user")
    {
        End::Cancelled
    } else if last["isApiErrorMessage"] == true {
        End::Failed
    } else if (stop_record || end_turn) && !pending {
        End::Finished
    } else {
        End::Open
    };
    Tail {
        end,
        pending,
        calling: calling(lines),
        asked: last["type"] == "user" && lines[at + 1..].iter().any(|v| v["type"] == "api-request"),
        answered: lines
            .iter()
            .rfind(|v| v["type"] == "assistant" && v["isApiErrorMessage"] != true)
            .and_then(|v| sessions::parse_time(v["timestamp"].as_str()?)),
        last_turn: last["timestamp"].as_str().and_then(sessions::parse_time),
    }
}

/// Whether a background job (shell, agent, monitor) started in these lines has not sent its notification.
fn background_pending(lines: &[Value]) -> bool {
    let mut pending: Vec<String> = Vec::new();
    for line in lines {
        let text = line.to_string();
        if text.contains("<task-notification>") {
            // 아직 돈다는 알림은 끝이 아니다.
            if text.contains("still running") || text.contains("waiting on its own background work")
            {
                continue;
            }
            pending.retain(|id| !text.contains(&format!("<task-id>{id}</task-id>")));
        } else if line["type"] == "user" {
            pending.extend(launched(&text));
        }
    }
    !pending.is_empty()
}

/// Whether a tool call of the last reply has no result yet. A reply is written one block per line, all
/// with its message id; the next request goes out once every call has its result, so a call left
/// open before that was cut off and no longer counts.
fn calling(lines: &[Value]) -> bool {
    let mut open: HashSet<&str> = HashSet::new();
    let mut reply = &Value::Null;
    for line in lines {
        let message = &line["message"];
        match line["type"].as_str() {
            Some("api-request") => open.clear(),
            Some("assistant") if message["id"] != *reply => {
                reply = &message["id"];
                open.clear();
            }
            Some("assistant" | "user") => {}
            _ => continue,
        }
        for block in message["content"].as_array().into_iter().flatten() {
            if block["type"] == "tool_use" {
                open.extend(block["id"].as_str());
            } else if let Some(id) = block["tool_use_id"].as_str() {
                open.remove(id);
            }
        }
    }
    !open.is_empty()
}

/// 도구 결과에서 띄운 백그라운드 일의 id.
fn launched(text: &str) -> Vec<String> {
    const MARKS: [&str; 4] = [
        "Command running in background with ID: ",
        "moved to the background (ID: ",
        "Async agent launched successfully",
        "Monitor started (task ",
    ];
    let id_after = |rest: &str| -> Option<String> {
        let id: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        (!id.is_empty()).then_some(id)
    };
    let mut out = Vec::new();
    for mark in MARKS {
        for (at, _) in text.match_indices(mark) {
            let rest = &text[at + mark.len()..];
            let id = if mark.starts_with("Async") {
                rest.split_once("agentId: ").and_then(|(_, r)| id_after(r))
            } else {
                id_after(rest)
            };
            out.extend(id);
        }
    }
    out
}

/// Codex 세션이 띄운 하위 에이전트 전부(하위 에이전트가 띄운 것까지).
/// 세션 기록은 `<sessions>/YYYY/MM/DD/` 아래에 있어 기록에서 네 단계 위가 `sessions` 폴더다.
fn codex_list(session: &Path, leader: Option<Leader>) -> Vec<Subagent> {
    let Some(root) = first_json(session) else {
        return Vec::new();
    };
    let Some(root_id) = root.pointer("/payload/id").and_then(Value::as_str) else {
        return Vec::new();
    };
    let Some(dir) = session.ancestors().nth(4) else {
        return Vec::new();
    };
    let since = codex_started(&root, session)
        .and_then(|t| t.checked_sub(CODEX_SCAN_SLACK))
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let mut files = Vec::new();
    codex_rollouts(dir, since, &mut files);
    // 하위 에이전트 기록만 남기고 (기록, 세션 번호, 띄운 쪽 번호)로.
    let spawned: Vec<(PathBuf, String, String)> = files
        .into_iter()
        .filter(|p| p != session)
        .filter_map(|p| {
            let record = codex_record(&p)?;
            Some((p, record.id, record.parent))
        })
        .collect();
    // 이 세션에서 시작해 띄운 쪽을 따라 내려간다. 고리가 있어도 한 번씩만 넣는다.
    let mut ours: HashSet<String> = HashSet::from([root_id.to_owned()]);
    let mut grew = true;
    while grew {
        grew = false;
        for (_, id, parent) in &spawned {
            if ours.contains(parent) && ours.insert(id.clone()) {
                grew = true;
            }
        }
    }
    let now = SystemTime::now();
    spawned
        .into_iter()
        .filter(|(_, id, _)| id != root_id && ours.contains(id))
        .filter_map(|(path, ..)| {
            let mut agent = read_codex(&path, now, leader)?;
            // 세션이 바로 띄운 것은 부모 줄이 없다.
            agent.parent = agent.parent.filter(|p| p != root_id);
            Some(agent)
        })
        .collect()
}

/// `dir` 아래의 Codex 세션 기록 중 `since` 뒤에 고친 것. 압축된 옛 기록은 보지 않는다.
fn codex_rollouts(dir: &Path, since: SystemTime, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        if path.is_dir() {
            codex_rollouts(&path, since, out);
        } else if sessions::is_rollout(&path)
            && entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t >= since)
        {
            out.push(path);
        }
    }
}

/// 하위 에이전트 기록의 `session_meta`에서 (띄운 쪽 세션 번호, 단계, 별명, 역할).
fn codex_spawn(meta: &Value) -> Option<(String, u32, Option<String>, Option<String>)> {
    if meta["type"] != "session_meta" {
        return None;
    }
    let spawn = meta.pointer("/payload/source/subagent/thread_spawn")?;
    let text = |key: &str| {
        spawn[key]
            .as_str()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
    };
    let depth = spawn["depth"]
        .as_u64()
        .and_then(|d| u32::try_from(d).ok())
        .unwrap_or(1)
        .max(1);
    Some((
        text("parent_thread_id")?,
        depth,
        text("agent_nickname"),
        text("agent_role").or_else(|| text("agent_type")),
    ))
}

/// Codex 세션이 시작한 시각. 첫 줄의 시각, 없으면 파일이 생긴 시각.
fn codex_started(meta: &Value, path: &Path) -> Option<SystemTime> {
    meta.pointer("/payload/timestamp")
        .or_else(|| meta.get("timestamp"))
        .and_then(Value::as_str)
        .and_then(sessions::parse_time)
        .or_else(|| fs::metadata(path).ok()?.created().ok())
}

/// What a Codex sub-agent's rollout says, apart from file times.
#[derive(Clone)]
struct CodexRecord {
    id: String,
    parent: String,
    depth: u32,
    name: Option<String>,
    role: Option<String>,
    started: Option<SystemTime>,
    end: End,
    /// A tool call of the last turn has no output yet.
    calling: bool,
}

/// The rollout read once per file version. `None` when it is not a sub-agent's.
fn codex_record(path: &Path) -> Option<CodexRecord> {
    static RECORDS: sessions::VersionCache<Option<CodexRecord>> = sessions::VersionCache::new();
    let file = fs::metadata(path).ok()?;
    RECORDS.get(path, &file, || {
        let meta = first_json(path)?;
        let (parent, depth, nickname, role) = codex_spawn(&meta)?;
        // Without a nickname, the first line of its task is the name.
        let name = nickname.or_else(|| {
            sessions::json_lines(path)
                .filter(sessions::codex_own(&meta))
                .take(64)
                .flat_map(|v| codex_entries(&v))
                .find_map(|e| match e {
                    Entry::Prompt(text) => Some(first_line(&text)),
                    _ => None,
                })
        });
        let lines = tail_lines(path, LOG_TAIL);
        Some(CodexRecord {
            id: meta.pointer("/payload/id")?.as_str()?.to_owned(),
            parent,
            depth,
            name,
            role,
            started: codex_started(&meta, path),
            end: codex_end(&lines),
            calling: codex_calling(&lines),
        })
    })
}

/// The last turn of a rollout: started is Open, complete is Finished, aborted is Cancelled, and
/// an `error` event in the turn is Failed even when the turn then completes. More work starts a new turn.
fn codex_end(lines: &[Value]) -> End {
    let mut end = End::Open;
    for line in lines.iter().filter(|v| v["type"] == "event_msg") {
        end = match line["payload"]["type"].as_str() {
            Some("task_started" | "turn_started") => End::Open,
            Some("task_complete" | "turn_complete") if end != End::Failed => End::Finished,
            Some("turn_aborted") => End::Cancelled,
            Some("error") => End::Failed,
            _ => end,
        };
    }
    end
}

/// Whether a tool call (`function_call`, `custom_tool_call`, …) of the last turn has no output yet.
fn codex_calling(lines: &[Value]) -> bool {
    let mut open: HashSet<&str> = HashSet::new();
    for line in lines {
        let item = &line["payload"];
        let kind = item["type"].as_str().unwrap_or_default();
        if line["type"] == "event_msg" && matches!(kind, "task_started" | "turn_started") {
            open.clear();
        } else if let Some(id) = item["call_id"].as_str().filter(|_| line["type"] == "response_item") {
            if kind.ends_with("_call") {
                open.insert(id);
            } else if kind.ends_with("_call_output") {
                open.remove(id);
            }
        }
    }
    !open.is_empty()
}

fn read_codex(path: &Path, now: SystemTime, leader: Option<Leader>) -> Option<Subagent> {
    let record = codex_record(path)?;
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    let started = record.started.unwrap_or(modified).min(modified);
    let owner = leader.filter(|l| owned(Some(l.start), started, modified));
    // Codex sub-agents run alongside the parent thread, so they can outlive its turn.
    let quiet = now.duration_since(modified).unwrap_or_default() > QUIET_LIMIT;
    let state = match record.end {
        End::Finished => State::Done,
        End::Failed => State::Failed,
        End::Cancelled => State::Cancelled,
        End::Open if owner.is_some_and(|l| working(l.turn, true, quiet, record.calling)) => State::Running,
        End::Open => State::Unknown,
    };
    let end = if state == State::Running {
        now
    } else {
        modified
    };
    let kind = record.role.unwrap_or_else(|| "agent".to_owned());
    Some(Subagent {
        id: record.id,
        name: record.name.unwrap_or_else(|| kind.clone()),
        kind,
        state,
        started,
        elapsed: end.duration_since(started).unwrap_or_default(),
        path: path.to_path_buf(),
        pane: None,
        parent: Some(record.parent),
        depth: record.depth,
    })
}

/// 첫 줄 JSON. Codex 첫 줄에는 긴 지침이 들어 있어 줄 하나만 읽는다.
const FIRST_LINE_MAX: u64 = 4 << 20;

fn first_json(path: &Path) -> Option<Value> {
    let mut line = String::new();
    // A first line larger than this is not a header worth parsing.
    BufReader::new(File::open(path).ok()?.take(FIRST_LINE_MAX))
        .read_line(&mut line)
        .ok()?;
    serde_json::from_str(&line).ok()
}

/// 기록 끝 `max` 바이트의 JSON 줄들. 중간에서 잘린 첫 줄은 버린다.
pub fn tail_lines(path: &Path, max: u64) -> Vec<Value> {
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let len = file.metadata().map_or(0, |m| m.len());
    let start = len.saturating_sub(max);
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(start)).is_err() || file.read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    let text = if start > 0 {
        text.split_once('\n').map_or("", |(_, rest)| rest)
    } else {
        &text
    };
    text.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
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

/// The progress in a subagent's record. Reads only the request at the start and the end of the
/// record. Codex records give the same entries.
pub fn log(path: &Path) -> Vec<Entry> {
    if let Some(entries) = Homes::new().and_then(|homes| other::log(&homes, path)) {
        return entries;
    }
    let entries_of: fn(&Value) -> Vec<Entry> = if sessions::is_rollout(path) {
        codex_entries
    } else {
        record_entries
    };
    let first = first_json(path).unwrap_or_default();
    let is_own = sessions::codex_own(&first);
    let is_long = fs::metadata(path).is_ok_and(|m| m.len() > LOG_TAIL);
    let lines = tail_lines(path, LOG_TAIL);
    // A tail that begins in the parent's conversation has all of the sub-agent's own lines.
    let is_cut = is_long && lines.first().is_none_or(&is_own);
    let mut entries = Vec::new();
    if is_cut {
        // The first line is the request it got.
        entries.extend(entries_of(&first));
        entries.push(Entry::Text(tr("agent.subagent.log_truncated").into()));
    }
    let tail: Vec<Entry> = lines.iter().filter(|line| is_own(line)).flat_map(entries_of).collect();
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
            "tool_result" => Some(result_entry(
                &content_text(&item["content"]),
                item["is_error"] == true,
            )),
            _ => None,
        })
        .collect()
}

/// 글이거나 `[{"text": ...}]` 조각들인 내용.
fn content_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// 도구 결과의 앞 몇 줄.
fn result_entry(text: &str, failed: bool) -> Entry {
    let all: Vec<&str> = text.trim().lines().collect();
    Entry::Result {
        lines: all.iter().take(RESULT_LINES).map(|l| clip(l)).collect(),
        more: all.len().saturating_sub(RESULT_LINES),
        failed,
    }
}

/// Codex 기록 한 줄(`response_item`)의 진행. 끼워 넣은 지침·환경 메시지와 생각은 뺀다.
fn codex_entries(value: &Value) -> Vec<Entry> {
    if value["type"] != "response_item" {
        return Vec::new();
    }
    let item = &value["payload"];
    let name = || item["name"].as_str().unwrap_or("tool").to_owned();
    match item["type"].as_str().unwrap_or_default() {
        "message" => {
            let user = match item["role"].as_str() {
                Some("user") => true,
                Some("assistant") => false,
                _ => return Vec::new(),
            };
            item["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|part| part["text"].as_str())
                .map(str::trim)
                .filter(|text| {
                    !text.is_empty()
                        && !(user && (text.starts_with('<') || text.starts_with("# AGENTS.md")))
                })
                .map(|text| {
                    if user {
                        Entry::Prompt(text.to_owned())
                    } else {
                        Entry::Text(text.to_owned())
                    }
                })
                .collect()
        }
        // The task from the agent that started it. Codex mostly keeps the task itself encrypted and
        // leaves the text after this heading empty.
        "agent_message" => item["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|part| part["text"].as_str()?.strip_prefix("Message Type: NEW_TASK\n"))
            .filter_map(|text| Some(text.split_once("\nPayload:\n")?.1.trim()))
            .filter(|task| !task.is_empty())
            .map(|task| Entry::Prompt(task.to_owned()))
            .collect(),
        "function_call" => {
            let input = item["arguments"]
                .as_str()
                .and_then(|a| serde_json::from_str(a).ok())
                .unwrap_or(Value::Null);
            vec![Entry::Tool {
                name: name(),
                summary: tool_summary(&input),
            }]
        }
        // 고칠 파일 묶음(`apply_patch`) 같은 날것 입력. 머리 줄을 건너뛴 첫 줄을 보인다.
        "custom_tool_call" => vec![Entry::Tool {
            name: name(),
            summary: item["input"]
                .as_str()
                .and_then(|input| {
                    input
                        .lines()
                        .map(str::trim)
                        .find(|l| !l.is_empty() && *l != "*** Begin Patch")
                })
                .map(clip)
                .unwrap_or_default(),
        }],
        "function_call_output" | "custom_tool_call_output" => {
            let output = &item["output"];
            let text = match output {
                Value::Object(_) => content_text(&output["content"]),
                other => content_text(other),
            };
            vec![codex_result(&text)]
        }
        _ => Vec::new(),
    }
}

/// 명령 결과 앞의 머리(`Chunk ID`·`Wall time`·종료 코드·`Output:`)를 떼고, 0이 아닌 종료 코드는 실패로 본다.
fn codex_result(text: &str) -> Entry {
    let (head, body) = match text.find("\nOutput:") {
        Some(at) => (&text[..at], &text[at + "\nOutput:".len()..]),
        None => ("", text),
    };
    let failed = head
        .lines()
        .find_map(|l| l.strip_prefix("Process exited with code "))
        .and_then(|code| code.trim().parse::<i64>().ok())
        .is_some_and(|code| code != 0);
    result_entry(body, failed)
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
        "cmd",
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
    .find_map(|key| match &input[key] {
        Value::String(text) => Some(first_line(text)),
        // Codex의 옛 `shell` 도구는 명령을 인자 배열로 넘긴다.
        Value::Array(parts) => {
            let words: Vec<&str> = parts.iter().filter_map(Value::as_str).collect();
            (!words.is_empty()).then(|| first_line(&words.join(" ")))
        }
        _ => None,
    })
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
    use crate::sessions::fixtures;

    const LEAD: &str = "5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5";

    /// A home with the fixture Claude Code session, its pid file and one subagent beside it.
    fn lead_home(home: &Path) -> PathBuf {
        let claude = home.join(".claude");
        let session = claude.join(format!("projects/-work-example-app/{LEAD}.jsonl"));
        let subagents = session.with_extension("").join("subagents");
        fs::create_dir_all(&subagents).unwrap();
        fs::create_dir_all(claude.join("sessions")).unwrap();
        fs::copy(fixtures::path("claude-code/session.jsonl"), &session).unwrap();
        fs::copy(fixtures::path("claude-code/session-pid.json"), claude.join("sessions/41001.json")).unwrap();
        for ext in ["jsonl", "meta.json"] {
            let name = format!("agent-a1b2c3d4e5f60718.{ext}");
            fs::copy(fixtures::path(&format!("claude-code/subagents/{name}")), subagents.join(name)).unwrap();
        }
        session
    }

    #[test]
    fn tab_finds_its_session_from_the_pid_file() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::tab_finds_its_session_from_the_pid_file"
        )) else {
            return;
        };
        let session = lead_home(&home);
        let cwd = Path::new("/work/example-app");
        // No live process claims the session, so the pid file decides.
        assert_eq!(session_file(41001, cwd), Some(session.clone()));
        assert_eq!(tab_session(crate::agent_cli::CLAUDE, 41001, cwd), Some(session));
        assert!(!disowned(41001));
        assert!(owns_session(41001, LEAD));
    }

    #[cfg(unix)]
    #[test]
    fn session_without_a_mark_is_found_by_its_start_time() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::session_without_a_mark_is_found_by_its_start_time"
        )) else {
            return;
        };
        let cwd = home.join("project");
        let dir = sessions::claude_project_dir(&home.join(".claude"), &cwd);
        fs::create_dir_all(&dir).unwrap();
        // This test process plays an old Claude Code that left no pid file: the one record first
        // written after it started is its session.
        let date = std::process::Command::new("date")
            .args(["-u", "+%Y-%m-%dT%H:%M:%S.000Z"])
            .output()
            .unwrap();
        let at = String::from_utf8(date.stdout).unwrap().trim().to_owned();
        let file = dir.join("0d6c1f2e-aa11-4b22-8c33-0123456789ab.jsonl");
        fs::write(&file, format!(r#"{{"type":"user","timestamp":"{at}","message":{{"content":"hi"}}}}"#)).unwrap();
        assert_eq!(session_file(std::process::id(), &cwd), Some(file));
        assert!(process_started(std::process::id()).is_some());
        assert!(process_starts(&[]).is_empty());
    }

    #[test]
    fn only_agent_records_under_the_agent_folders_are_readable() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::only_agent_records_under_the_agent_folders_are_readable"
        )) else {
            return;
        };
        let session = lead_home(&home);
        let agent = session.with_extension("").join("subagents/agent-a1b2c3d4e5f60718.jsonl");
        assert!(readable(&agent));
        // Not yet written: the description file alone is enough.
        assert!(readable(&agent.with_file_name("agent-new.jsonl")));
        assert!(!readable(&session));
        assert!(!readable(&home.join("agent-x.jsonl")));
        let rollout = home.join(".codex/sessions/2026/rollout-x.jsonl");
        fs::create_dir_all(rollout.parent().unwrap()).unwrap();
        fs::write(&rollout, "").unwrap();
        assert!(readable(&rollout));
        let sneaky = session.with_extension("").join("subagents/../../agent-x.jsonl");
        assert!(!readable(&sneaky));
    }

    #[test]
    fn team_members_without_a_live_pane_are_not_listed() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::team_members_without_a_live_pane_are_not_listed"
        )) else {
            return;
        };
        let session = lead_home(&home);
        let team = home.join(".claude/teams/session-5f0c1d2e/config.json");
        fs::create_dir_all(team.parent().unwrap()).unwrap();
        fs::copy(fixtures::path("claude-code/team-config.json"), &team).unwrap();
        // The tmux servers here are empty, so only the subagent record is listed.
        let agents = list(&session, None);
        assert_eq!(agents.len(), 1, "{agents:?}");
        assert!(agents[0].pane.is_none());
        assert_eq!(agent(&agents[0].path, None).map(|a| a.id), Some(agents[0].id.clone()));
    }

    #[test]
    fn state_tips_say_how_long_it_ran() {
        let now = SystemTime::now();
        let sub = Subagent {
            id: "a".into(),
            name: "n".into(),
            kind: "k".into(),
            state: State::Done,
            started: now - Duration::from_secs(120),
            elapsed: Duration::from_secs(60),
            path: PathBuf::new(),
            pane: None,
            parent: None,
            depth: 1,
        };
        let tips: Vec<String> = [
            State::Running,
            State::Waiting,
            State::Done,
            State::Failed,
            State::Cancelled,
            State::Unknown,
        ]
        .into_iter()
        .map(|s| state_tip(&sub, s, now))
        .collect();
        let took = elapsed_text(Duration::from_secs(60));
        assert!(tips.iter().all(|t| !t.is_empty()));
        assert_eq!(
            tips[2],
            tr_args("agent.subagent.tip.done", &[("t", &took), ("ago", &took)])
        );
        let unique: HashSet<&String> = tips.iter().collect();
        assert_eq!(unique.len(), tips.len());
    }

    /// Contract: subagent description files, transcripts, team configs and Codex sub-agent
    /// rollouts, unchanged when a newer CLI adds fields and records.
    #[test]
    fn contract_subagent_records() {
        let claude = "claude-code/subagents/agent-a1b2c3d4e5f60718";
        let codex = "codex/subagent/rollout-2026-11-30T09-02-00-019a0b1d-0000-7000-8000-00000000a001.jsonl";
        let now = SystemTime::now();
        for unknowns in [false, true] {
            let tag = if unknowns { "sub-new" } else { "sub" };
            let text = |rel: &str| {
                let text = fixtures::text(rel);
                if unknowns { fixtures::with_unknowns(&text) } else { text }
            };
            let meta = fixtures::json(&format!("{claude}.meta.json"));
            let meta = if unknowns { fixtures::with_unknown_field(&meta) } else { meta };
            let path = fixtures::write_temp(tag, "agent-a1b2c3d4e5f60718.jsonl", &text(&format!("{claude}.jsonl")));
            fs::write(path.with_extension("meta.json"), meta.to_string()).unwrap();
            let agent = read(path.clone(), now, None).unwrap();
            assert_eq!(
                (agent.id.as_str(), agent.name.as_str(), agent.kind.as_str(), agent.state),
                ("a1b2c3d4e5f60718", "Find parse_date callers", "Explore", State::Done)
            );
            assert_eq!((agent.parent.as_deref(), agent.depth), (Some("f0e1d2c3b4a59687"), 2));
            assert_eq!(
                log(&path),
                vec![
                    Entry::Prompt("Find every caller of parse_date and report the file and line.".into()),
                    Entry::Text("Searching for callers.".into()),
                    Entry::Tool { name: "Grep".into(), summary: "/work/example-app/src".into() },
                    Entry::Result {
                        lines: vec!["src/main.rs:12".into(), "src/report.rs:40".into(), "src/report.rs:77".into()],
                        more: 1,
                        failed: false,
                    },
                    Entry::Text("Found four callers of parse_date.".into()),
                ]
            );
            let _ = fs::remove_dir_all(path.parent().unwrap());

            let name = Path::new(codex).file_name().unwrap().to_str().unwrap();
            let path = fixtures::write_temp(tag, name, &text(codex));
            let agent = read_codex(&path, now, None).unwrap();
            assert_eq!(
                (agent.id.as_str(), agent.name.as_str(), agent.kind.as_str(), agent.state),
                ("019a0b1d-0000-7000-8000-00000000a001", "Ada", "explorer", State::Done)
            );
            assert_eq!(
                (agent.parent.as_deref(), agent.depth),
                (Some("019a0b1c-2d3e-7f40-8152-6374a5b6c7d8"), 1)
            );
            assert_eq!(
                log(&path),
                // Nothing of the parent's conversation; the task itself is encrypted.
                vec![
                    Entry::Tool { name: "exec_command".into(), summary: "grep -rn parse_date src".into() },
                    Entry::Result {
                        lines: vec!["src/main.rs:12".into(), "src/report.rs:40".into()],
                        more: 0,
                        failed: false,
                    },
                    Entry::Text("Two callers: src/main.rs:12 and src/report.rs:40.".into()),
                ]
            );
            let _ = fs::remove_dir_all(path.parent().unwrap());

            let interrupted: Vec<Value> = text("claude-code/interrupted.jsonl")
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect();
            assert_eq!(tail_of(&interrupted).end, End::Cancelled);
        }

        let team = fixtures::json("claude-code/team-config.json");
        for team in [team.clone(), fixtures::with_unknown_field(&team)] {
            let members = team_panes(&team, "5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5");
            // Only the tmux member with a well-formed pane id; the in-process lead has no pane.
            let found: Vec<_> = members.iter().map(|m| (m.name.as_str(), m.pane.as_str(), m.kind.as_str())).collect();
            assert_eq!(found, vec![("tester", "%7", "general-purpose")]);
            assert!(team_panes(&team, "another-session").is_empty());
        }
    }

    /// An event kind this version does not know keeps the turn state it had.
    #[test]
    fn unknown_codex_events_keep_the_turn_state() {
        let event = |kind: &str| serde_json::json!({"type": "event_msg", "payload": {"type": kind}});
        let lines = [event("task_started"), event("task_complete"), event("future_event")];
        assert_eq!(codex_end(&lines), End::Finished);
        assert_eq!(codex_end(&[event("task_started"), event("future_event")]), End::Open);
    }

    #[test]
    fn subagent_end_waits_for_background_work() {
        let user = |text: &str| serde_json::json!({"type": "user", "message": {"content": [{"type": "tool_result", "content": text}]}});
        let end = serde_json::json!({"type": "assistant", "message": {"stop_reason": "end_turn", "content": []}});
        let tool = serde_json::json!({"type": "assistant", "message": {"stop_reason": "tool_use", "content": []}});
        let ended = |lines: &[Value]| tail_of(lines).end == End::Finished;
        assert!(ended(std::slice::from_ref(&end)));
        assert!(!ended(std::slice::from_ref(&tool)));
        assert!(!ended(&[]));
        // 백그라운드 셸을 띄우고 첫 차례가 끝났다: 아직 끝이 아니다.
        let shell = user("Command running in background with ID: b7x. Output is being written to: /t");
        assert!(!ended(&[shell.clone(), end.clone()]));
        // 아직 돈다는 알림은 끝이 아니다.
        let still = user("<task-notification><task-id>b7x</task-id> still running</task-notification>");
        assert!(!ended(&[shell.clone(), still, end.clone()]));
        let note = user("<task-notification><task-id>b7x</task-id><status>completed</status></task-notification>");
        assert!(ended(&[shell.clone(), note.clone(), end.clone()]));
        // 에이전트·모니터도 같다.
        let agent = user("Async agent launched successfully. (meta)\nagentId: a1b2 (internal ID)");
        assert_eq!(launched(&agent.to_string()), vec!["a1b2".to_owned()]);
        assert!(!ended(&[agent, end.clone()]));
        assert_eq!(launched("Monitor started (task m9, timeout 60s)"), vec!["m9".to_owned()]);
        // 알림 뒤에 다시 일하면 그 차례 끝을 본다.
        assert!(!ended(&[shell, note, end, tool]));
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cozzle-sub-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_only_agent_logs() {
        let dir = temp_dir("readable");
        let projects = dir.join("claude/projects");
        let codex = dir.join("codex/sessions");
        let subs = projects.join("p/s1/subagents");
        fs::create_dir_all(subs.join("workflows/wf")).unwrap();
        fs::create_dir_all(codex.join("2026/11/30")).unwrap();
        fs::create_dir_all(dir.join("outside")).unwrap();
        fs::write(subs.join("agent-a1.jsonl"), "").unwrap();
        fs::write(subs.join("workflows/wf/agent-w1.jsonl"), "").unwrap();
        fs::write(projects.join("p/s1.jsonl"), "").unwrap();
        fs::write(dir.join("outside/agent-x.jsonl"), "").unwrap();
        fs::write(codex.join("2026/11/30/rollout-1.jsonl"), "").unwrap();
        fs::write(codex.join("2026/11/30/notes.jsonl"), "").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            dir.join("outside/agent-x.jsonl"),
            subs.join("agent-x.jsonl"),
        )
        .unwrap();
        let ok = |p: PathBuf| readable_in(&p, &projects, &codex);
        assert!(ok(subs.join("agent-a1.jsonl")));
        assert!(ok(subs.join("workflows/wf/agent-w1.jsonl")));
        // 설명 파일만 있는 동안의 기록 자리.
        assert!(ok(subs.join("agent-a2.jsonl")));
        assert!(ok(codex.join("2026/11/30/rollout-1.jsonl")));
        assert!(!ok(projects.join("p/s1.jsonl")));
        assert!(!ok(codex.join("2026/11/30/notes.jsonl")));
        assert!(!ok(dir.join("outside/agent-x.jsonl")));
        assert!(!ok(subs.join("../subagents/agent-a1.jsonl")));
        #[cfg(unix)]
        assert!(!ok(subs.join("agent-x.jsonl")));
        fs::remove_dir_all(&dir).unwrap();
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
        // No finish record and no live process to own it: not running, and not guessed done.
        assert_eq!(agents[1].state, State::Unknown);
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
        let mut agents = list(&session, idle(before));
        agents.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(agents.len(), 2);
        assert_eq!(agents[0].name, "사이드바 고치기");
        assert_eq!(agents[0].state, State::Running);
        assert_eq!(agents[0].path, subs.join("agent-a1.jsonl"));
        assert_eq!(agents[1].state, State::Done);
        // 기록이 생겨도 한 줄로 센다.
        fs::write(subs.join("agent-a1.jsonl"), "{}\n").unwrap();
        let again = list(&session, idle(before));
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(again.len(), 2);
    }

    // ── State fixtures: the shape of real records, with made-up content. ──

    const T0: &str = "2020-01-01T00:00:00.000Z";
    const T1: &str = "2020-01-01T00:10:00.000Z";

    fn at(text: &str) -> SystemTime {
        sessions::parse_time(text).unwrap()
    }

    fn reply(stop: Option<&str>, at: &str) -> Value {
        serde_json::json!({"isSidechain": true, "agentId": "a1", "type": "assistant", "timestamp": at,
            "message": {"role": "assistant", "content": [{"type": "text", "text": "report"}], "stop_reason": stop}})
    }

    fn tool_use(at: &str) -> Value {
        serde_json::json!({"isSidechain": true, "agentId": "a1", "type": "assistant", "timestamp": at,
            "message": {"role": "assistant", "content": [{"type": "tool_use", "name": "Bash", "input": {}}], "stop_reason": "tool_use"}})
    }

    /// A tool call with its id, as a line of the reply `message`.
    fn call(message: &str, id: &str) -> Value {
        serde_json::json!({"type": "assistant", "timestamp": T0,
            "message": {"id": message, "content": [{"type": "tool_use", "id": id, "name": "Bash", "input": {}}]}})
    }

    fn returned(id: &str) -> Value {
        serde_json::json!({"type": "user", "timestamp": T0,
            "message": {"content": [{"type": "tool_result", "tool_use_id": id, "content": "ok"}]}})
    }

    fn tool_result(text: &str, at: &str) -> Value {
        serde_json::json!({"isSidechain": true, "agentId": "a1", "type": "user", "timestamp": at,
            "message": {"role": "user", "content": [{"type": "tool_result", "content": text}]}})
    }

    fn user_text(text: &str, at: &str) -> Value {
        serde_json::json!({"isSidechain": true, "agentId": "a1", "type": "user", "timestamp": at,
            "message": {"role": "user", "content": [{"type": "text", "text": text}]}})
    }

    /// The line Claude Code writes after a hook ran.
    fn hook_line(event: &str) -> Value {
        serde_json::json!({"isSidechain": true, "agentId": "a1", "type": "attachment", "timestamp": T0,
            "attachment": {"type": "hook_success", "hookName": event, "hookEvent": event, "exitCode": 0}})
    }

    fn api_error(at: &str) -> Value {
        serde_json::json!({"isSidechain": true, "agentId": "a1", "type": "assistant", "timestamp": at,
            "isApiErrorMessage": true, "error": "server_error",
            "message": {"role": "assistant", "content": [{"type": "text", "text": "API Error"}], "stop_reason": "stop_sequence"}})
    }

    /// A live leader whose turn is over.
    fn idle(start: SystemTime) -> Option<Leader> {
        Some(Leader { start, turn: false })
    }

    /// A live leader in a turn.
    fn busy(start: SystemTime) -> Option<Leader> {
        Some(Leader { start, turn: true })
    }

    fn signals(lines: &[Value], owned: bool) -> Signals {
        Signals {
            finished: false,
            stopped_by_user: false,
            meta_at: None,
            hook_stop: None,
            tail: tail_of(lines),
            owned,
            turn: true,
            outlives_turn: false,
            quiet: false,
            cut_off: false,
        }
    }

    fn jsonl(lines: &[Value]) -> String {
        lines.iter().map(|l| l.to_string() + "\n").collect()
    }

    /// A session folder with one subagent `a1`: its description file and transcript.
    fn one_agent(name: &str, meta: &str, lines: &[Value]) -> (PathBuf, PathBuf) {
        let dir = temp_dir(name);
        let path = dir.join("agent-a1.jsonl");
        fs::write(&path, jsonl(lines)).unwrap();
        fs::write(dir.join("agent-a1.meta.json"), meta).unwrap();
        (dir, path)
    }

    #[test]
    fn finished_subagent_is_not_shown_running() {
        // A reply written in pieces has no stop_reason; the stop hook line is the end record.
        let pieces = [
            tool_use(T0),
            tool_result("ok", T0),
            reply(None, T0),
            hook_line("SubagentStop"),
        ];
        assert_eq!(tail_of(&pieces).end, End::Finished);
        assert_eq!(resolve(&signals(&pieces, true)), State::Done);
        // A subagent that hands its result back through a tool ends on the tool result.
        let handback = [
            tool_use(T0),
            tool_result("ok", T0),
            hook_line("PostToolUse"),
            hook_line("SubagentStop"),
        ];
        assert_eq!(resolve(&signals(&handback, true)), State::Done);
        // Other hook lines after the last turn are not an end.
        let working = [
            tool_use(T0),
            tool_result("ok", T0),
            hook_line("PostToolUse"),
        ];
        assert_eq!(resolve(&signals(&working, true)), State::Running);
        // Without any hook, the hook mark or the description file still ends it.
        let silent = [tool_use(T0), tool_result("ok", T0)];
        let mut by_hook = signals(&silent, true);
        by_hook.hook_stop = Some(at(T0));
        assert_eq!(resolve(&by_hook), State::Done);
        let mut by_meta = signals(&silent, true);
        (by_meta.finished, by_meta.meta_at) = (true, Some(at(T0)));
        assert_eq!(resolve(&by_meta), State::Done);
        // The end record sits behind one line larger than the first tail read.
        let big = "x".repeat(DONE_TAIL as usize + 1024);
        let (dir, path) = one_agent(
            "big-tail",
            r#"{"agentType":"workflow-subagent","workflowPhase":"Build"}"#,
            &[
                reply(None, T0),
                serde_json::json!({"type": "api-request-blob", "message": big}),
                hook_line("SubagentStop"),
            ],
        );
        let done = read(path, SystemTime::now(), busy(SystemTime::UNIX_EPOCH));
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(done.unwrap().state, State::Done);
    }

    #[test]
    fn running_subagent_is_not_shown_done() {
        // Quiet for hours (waiting on a long build) during its parent's turn: still running.
        let (dir, path) = one_agent(
            "quiet",
            r#"{"agentType":"Explore","requestShape":"background"}"#,
            &[call("m1", "t1")],
        );
        let leader = SystemTime::now() - Duration::from_secs(60);
        let later = SystemTime::now() + Duration::from_secs(5 * 3600);
        let quiet = read(path, later, busy(leader));
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(quiet.unwrap().state, State::Running);
        // The stop hook also fires while it waits for its own background shell.
        let shell = tool_result(
            "Command running in background with ID: b7x. Output is being written to: /t",
            T0,
        );
        let waiting = [
            shell.clone(),
            reply(Some("end_turn"), T0),
            hook_line("SubagentStop"),
        ];
        let mut paused = signals(&waiting, true);
        paused.hook_stop = Some(at(T0));
        assert_eq!(resolve(&paused), State::Running);
        let note = user_text(
            "<task-notification><task-id>b7x</task-id><status>completed</status></task-notification>",
            T0,
        );
        let woken = [
            shell,
            reply(Some("end_turn"), T0),
            note,
            reply(Some("end_turn"), T0),
        ];
        assert_eq!(resolve(&signals(&woken, true)), State::Done);
        // Sent more work after it finished: the old finish marks are stale.
        let again = [
            reply(Some("end_turn"), T0),
            hook_line("SubagentStop"),
            user_text("one more thing", T1),
            tool_use(T1),
        ];
        let mut resumed = signals(&again, true);
        (resumed.finished, resumed.meta_at, resumed.hook_stop) = (true, Some(at(T0)), Some(at(T0)));
        assert_eq!(resolve(&resumed), State::Running);
        // And finished again.
        resumed.hook_stop = Some(at(T1));
        assert_eq!(resolve(&resumed), State::Done);
    }

    #[test]
    fn background_subagent_runs_after_the_parent_turn_ended() {
        // A background subagent keeps working after the parent's turn, with a transcript or
        // (in its own worktree) with only the description file, until its own end record.
        let meta = r#"{"agentType":"general-purpose","description":"long job","requestShape":"background","toolUseId":"t1"}"#;
        let (dir, path) = one_agent("background", meta, &[tool_use(T0), tool_result("ok", T0)]);
        let leader = idle(SystemTime::now() - Duration::from_secs(60));
        let now = SystemTime::now() + Duration::from_secs(60);
        let with_log = read(path.clone(), now, leader).unwrap();
        fs::remove_file(&path).unwrap();
        let meta_only = read(path.clone(), now, leader).unwrap();
        fs::write(
            dir.join("agent-a1.meta.json"),
            meta.replace('}', r#","finished":true}"#),
        )
        .unwrap();
        let finished = read(path, now, leader).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(with_log.state, State::Running);
        assert!(with_log.elapsed >= Duration::from_secs(60));
        assert_eq!(meta_only.state, State::Running);
        assert_eq!(finished.state, State::Done);
    }

    /// Running means working now. The user report: an idle tab whose subagent row still said
    /// running, because the live process alone was taken as "running".
    #[test]
    fn running_means_really_working() {
        let fg = r#"{"agentType":"Explore","requestShape":"foreground"}"#;
        let bg = r#"{"agentType":"Explore","requestShape":"background"}"#;
        let start = SystemTime::now() - Duration::from_secs(60);
        let soon = SystemTime::now() + Duration::from_secs(5);
        let quiet = SystemTime::now() + QUIET_LIMIT + Duration::from_secs(60);
        let state = |name: &str, meta: &str, lines: &[Value], now, leader| {
            let (dir, path) = one_agent(&format!("work-{name}"), meta, lines);
            let state = read(path, now, leader).unwrap().state;
            fs::remove_dir_all(&dir).unwrap();
            state
        };
        let open = [tool_use(T0), tool_result("ok", T0)];
        let job = [
            tool_use(T0),
            tool_result(
                "Command running in background with ID: b7x. Output is being written to: /t",
                T0,
            ),
        ];
        let nested = r#"{"agentType":"Explore","parentAgentId":"p","spawnDepth":2}"#;
        let cases = [
            // A foreground subagent cannot outlive its parent's turn, however fresh its transcript.
            ("fg-idle", fg, &open, soon, idle(start), State::Unknown),
            ("fg-busy", fg, &open, quiet, busy(start), State::Running),
            // A background one works on after the turn while it writes its transcript,
            ("bg-fresh", bg, &open, soon, idle(start), State::Running),
            // but not once it has been quiet past the limit with nothing of its own pending,
            ("bg-quiet", bg, &open, quiet, idle(start), State::Unknown),
            // unless it waits on its own background job.
            ("bg-job", bg, &job, quiet, idle(start), State::Running),
            // Started by another subagent: not tied to the tab's turn either.
            ("nested", nested, &open, soon, idle(start), State::Running),
            ("nest-old", nested, &open, quiet, idle(start), State::Unknown),
            // An active turn of the tab says nothing about either.
            ("bg-busy", bg, &open, quiet, busy(start), State::Unknown),
            ("nest-busy", nested, &open, quiet, busy(start), State::Unknown),
            ("bg-busy-job", bg, &job, quiet, busy(start), State::Running),
        ];
        for (name, meta, lines, now, leader, want) in cases {
            assert_eq!(state(name, meta, lines, now, leader), want, "{name}");
        }
    }

    /// A tool that runs for longer than `QUIET_LIMIT` writes nothing, and its subagent still works.
    #[test]
    fn an_open_tool_call_is_work() {
        let request = serde_json::json!({"type": "api-request"});
        let cases = [
            ("runs", vec![call("m1", "t1")], true),
            ("back", vec![call("m1", "t1"), returned("t1")], false),
            // Calls of one reply run side by side, and a result can come between their lines.
            ("one of two", vec![call("m1", "t1"), returned("t1"), call("m1", "t2")], true),
            ("last of two", vec![call("m1", "t1"), call("m1", "t2"), returned("t2")], true),
            ("both", vec![call("m1", "t1"), call("m1", "t2"), returned("t2"), returned("t1")], false),
            // The end of the two subagents in the user report.
            ("asked", vec![call("m1", "t1"), returned("t1"), request.clone()], false),
            // A call cut off in an earlier run of the same subagent.
            ("left over", vec![call("m1", "t1"), request], false),
            ("left over, then a reply", vec![call("m1", "t1"), call("m2", "t2"), returned("t2")], false),
        ];
        for (name, lines, want) in cases {
            assert_eq!(calling(&lines), want, "{name}");
            let mut quiet = signals(&lines, true);
            (quiet.outlives_turn, quiet.quiet) = (true, true);
            let state = if want { State::Running } else { State::Unknown };
            assert_eq!(resolve(&quiet), state, "{name}");
        }
        let item = |kind: &str| serde_json::json!({"type": "response_item", "payload": {"type": kind, "call_id": "c1"}});
        let turn = serde_json::json!({"type": "event_msg", "payload": {"type": "task_started"}});
        assert!(codex_calling(&[turn.clone(), item("function_call")]));
        assert!(!codex_calling(&[item("function_call"), item("function_call_output")]));
        assert!(!codex_calling(&[item("custom_tool_call"), turn]));
    }

    /// The user report: two subagents cut off in the middle of a request still said "running, 9h 38m",
    /// because the turn of their tab went on.
    #[test]
    fn a_request_that_was_cut_off_is_not_running() {
        let request = serde_json::json!({"type": "api-request"});
        let asked = [tool_use(T0), tool_result("ok", T0), request.clone()];
        // One tool of two is back; the other, a build of hours, still runs. No request goes out before that.
        let building = [request.clone(), call("m1", "t1"), call("m1", "t2"), returned("t1")];
        let job = tool_result("Command running in background with ID: b7x. Output is being written to: /t", T0);
        let waits_for_job = [job, request, reply(Some("end_turn"), T0)];
        let late = "2020-01-01T01:00:00.000Z";
        let went_on = [reply(None, late)];
        // Nine hours of silence are enough for one that outlives the turn; the parent's answers decide for
        // a foreground one, whose turn is still active.
        let cases = [
            ("parent went on", &asked[..], &went_on[..], State::Unknown, State::Unknown),
            ("parent just now", &asked[..], &[reply(None, T1)][..], State::Unknown, State::Running),
            ("offline", &asked[..], &[reply(None, T0), api_error(late)][..], State::Unknown, State::Running),
            ("no parent record", &asked[..], &[][..], State::Unknown, State::Running),
            ("long tool", &building[..], &went_on[..], State::Running, State::Running),
            ("background job", &waits_for_job[..], &went_on[..], State::Running, State::Running),
        ];
        for (name, lines, parent, want, foreground) in cases {
            let root = temp_dir("cut-off");
            let dir = root.join("s1/subagents");
            fs::create_dir_all(&dir).unwrap();
            for (id, meta, above, want) in [
                ("a1", r#"{"requestShape":"background"}"#, root.join("s1.jsonl"), want),
                ("a2", r#"{"spawnDepth":2,"parentAgentId":"p1"}"#, dir.join("agent-p1.jsonl"), want),
                ("a3", r#"{"requestShape":"foreground"}"#, root.join("s1.jsonl"), foreground),
            ] {
                let path = dir.join(format!("agent-{id}.jsonl"));
                fs::write(&path, jsonl(lines)).unwrap();
                fs::write(path.with_extension("meta.json"), meta).unwrap();
                fs::write(above, jsonl(parent)).unwrap();
                let now = SystemTime::now() + Duration::from_secs(9 * 3600);
                let found = read(path, now, busy(SystemTime::now() - Duration::from_secs(60))).unwrap();
                assert_eq!(found.state, want, "{name}, {id}");
            }
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn nested_subagents_keep_their_own_state() {
        let dir = temp_dir("nested-state");
        let session = dir.join("s1.jsonl");
        fs::write(&session, "").unwrap();
        let subs = dir.join("s1").join("subagents");
        fs::create_dir_all(&subs).unwrap();
        let write = |id: &str, meta: &str, lines: &[Value]| {
            fs::write(subs.join(format!("agent-{id}.meta.json")), meta).unwrap();
            fs::write(subs.join(format!("agent-{id}.jsonl")), jsonl(lines)).unwrap();
        };
        // The parent finished while a child it started still runs, and another child failed.
        write(
            "p",
            r#"{"agentType":"general-purpose","finished":true}"#,
            &[reply(Some("end_turn"), T0)],
        );
        write(
            "c1",
            r#"{"agentType":"Explore","parentAgentId":"p","spawnDepth":2}"#,
            &[tool_use(T0)],
        );
        write(
            "c2",
            r#"{"agentType":"Explore","parentAgentId":"p","spawnDepth":2}"#,
            &[api_error(T0)],
        );
        write(
            "g",
            r#"{"agentType":"Explore","parentAgentId":"c1","spawnDepth":3}"#,
            &[user_text("[Request interrupted by user]", T0)],
        );
        let agents = list(&session, idle(SystemTime::now() - Duration::from_secs(60)));
        fs::remove_dir_all(&dir).unwrap();
        let mut states: Vec<(&str, Option<&str>, State)> = agents
            .iter()
            .map(|a| (a.id.as_str(), a.parent.as_deref(), a.state))
            .collect();
        states.sort_by_key(|s| s.0);
        assert_eq!(
            states,
            [
                ("c1", Some("p"), State::Running),
                ("c2", Some("p"), State::Failed),
                ("g", Some("c1"), State::Cancelled),
                ("p", None, State::Done),
            ]
        );
        // Children still follow their parent.
        let order: Vec<&str> = agents.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(order[0], "p");
        let pos = |id: &str| order.iter().position(|o| *o == id).unwrap();
        assert_eq!(pos("g"), pos("c1") + 1);
    }

    #[test]
    fn cancelled_subagent_is_not_running_or_done() {
        // Esc while it worked: the transcript ends with the interruption.
        let cut = [
            tool_use(T0),
            user_text("[Request interrupted by user for tool use]", T0),
        ];
        assert_eq!(resolve(&signals(&cut, true)), State::Cancelled);
        // Stopped from the task list: the description file says who stopped it.
        let mut stopped = signals(
            &[reply(Some("end_turn"), T0), hook_line("SubagentStop")],
            true,
        );
        (stopped.finished, stopped.stopped_by_user, stopped.meta_at) = (true, true, Some(at(T0)));
        assert_eq!(resolve(&stopped), State::Cancelled);
        let mut no_finish = signals(&[tool_use(T0)], true);
        (no_finish.stopped_by_user, no_finish.meta_at) = (true, Some(at(T0)));
        assert_eq!(resolve(&no_finish), State::Cancelled);
        // An interruption the subagent recovered from is not the end.
        let on = [
            user_text("[Request interrupted by user]", T0),
            user_text("go on", T1),
            tool_use(T1),
        ];
        assert_eq!(resolve(&signals(&on, true)), State::Running);
    }

    #[test]
    fn errored_subagent_is_failed() {
        let failed = [
            tool_use(T0),
            tool_result("ok", T0),
            api_error(T0),
            hook_line("SubagentStop"),
        ];
        assert_eq!(tail_of(&failed).end, End::Failed);
        assert_eq!(resolve(&signals(&failed, true)), State::Failed);
        // "finished" in the description file does not turn an error into a success.
        let mut marked = signals(&failed, false);
        (marked.finished, marked.meta_at, marked.hook_stop) = (true, Some(at(T0)), Some(at(T0)));
        assert_eq!(resolve(&marked), State::Failed);
        // An error it retried past is not the end.
        let retried = [api_error(T0), reply(Some("end_turn"), T1)];
        assert_eq!(resolve(&signals(&retried, true)), State::Done);
    }

    #[test]
    fn children_of_a_gone_or_interrupted_parent() {
        let (dir, path) = one_agent(
            "gone",
            r#"{"agentType":"Explore","requestShape":"background"}"#,
            &[tool_use(T0)],
        );
        let now = SystemTime::now();
        // The parent process ended (or cannot be found): its child cannot be running.
        let gone = read(path.clone(), now, None).unwrap();
        // Esc in the parent leaves a background child running under the same process.
        let esc = read(path.clone(), now, idle(now - Duration::from_secs(60))).unwrap();
        // A foreground child is interrupted with the parent.
        fs::write(
            &path,
            jsonl(&[tool_use(T0), user_text("[Request interrupted by user]", T0)]),
        )
        .unwrap();
        let cut = read(path.clone(), now, idle(now - Duration::from_secs(60))).unwrap();
        // A child that had finished stays done after the parent is gone.
        fs::write(&path, jsonl(&[reply(Some("end_turn"), T0)])).unwrap();
        let done = read(path, now, None).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(gone.state, State::Unknown);
        assert_eq!(esc.state, State::Running);
        assert_eq!(cut.state, State::Cancelled);
        assert_eq!(done.state, State::Done);
    }

    #[test]
    fn resumed_session_subagents() {
        let (dir, path) = one_agent("resumed", r#"{"agentType":"Explore"}"#, &[tool_use(T0)]);
        let now = SystemTime::now();
        // The process that resumed the session started after this subagent was last written:
        // the process that ran it is gone.
        let new_leader = now + Duration::from_secs(60);
        let old = read(
            path.clone(),
            now + Duration::from_secs(120),
            busy(new_leader),
        )
        .unwrap();
        // The resumed process sent it more work: it writes to the transcript again.
        let file = fs::File::options().append(true).open(&path).unwrap();
        file.set_modified(new_leader + Duration::from_secs(30))
            .unwrap();
        let continued = read(
            path.clone(),
            now + Duration::from_secs(120),
            busy(new_leader),
        )
        .unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(old.state, State::Unknown);
        assert_eq!(continued.state, State::Running);
        // The pure rule, with the one-second grain of process start times.
        let t = at(T0);
        assert!(owned(
            Some(t),
            t - Duration::from_secs(1),
            t - Duration::from_secs(1)
        ));
        assert!(!owned(
            Some(t),
            t - Duration::from_secs(60),
            t - Duration::from_secs(30)
        ));
        assert!(owned(
            Some(t),
            t - Duration::from_secs(60),
            t + Duration::from_secs(30)
        ));
        assert!(!owned(None, t, t));
    }

    #[test]
    fn many_subagents_at_once() {
        let dir = temp_dir("many");
        let session = dir.join("s1.jsonl");
        fs::write(&session, "").unwrap();
        let subs = dir.join("s1").join("subagents");
        fs::create_dir_all(&subs).unwrap();
        for i in 0..120 {
            let (meta, lines) = match i % 4 {
                0 => (r#"{"agentType":"Explore"}"#, vec![tool_use(T0)]),
                1 => (
                    r#"{"agentType":"Explore","finished":true}"#,
                    vec![reply(Some("end_turn"), T0)],
                ),
                2 => (r#"{"agentType":"Explore"}"#, vec![api_error(T0)]),
                _ => (
                    r#"{"agentType":"Explore"}"#,
                    vec![user_text("[Request interrupted by user]", T0)],
                ),
            };
            fs::write(subs.join(format!("agent-m{i}.meta.json")), meta).unwrap();
            fs::write(subs.join(format!("agent-m{i}.jsonl")), jsonl(&lines)).unwrap();
        }
        let leader = busy(SystemTime::now() - Duration::from_secs(60));
        let agents = list(&session, leader);
        // A second poll gives the same answer (unchanged transcripts are not read again).
        let again = list(&session, leader);
        fs::remove_dir_all(&dir).unwrap();
        let count = |state| agents.iter().filter(|a| a.state == state).count();
        assert_eq!(agents.len(), 120);
        assert_eq!(
            [State::Running, State::Done, State::Failed, State::Cancelled].map(count),
            [30, 30, 30, 30]
        );
        let states = |list: &[Subagent]| {
            list.iter()
                .map(|a| (a.id.clone(), a.state))
                .collect::<Vec<_>>()
        };
        assert_eq!(states(&agents), states(&again));
    }

    #[test]
    fn one_session_belongs_to_one_process() {
        let t = |s: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        // Three live processes resumed with the same id (by pid file, hook record or `--resume`
        // argument, all the same here): only the one started last owns it.
        let claims = vec![
            (10, t(100), "s".to_owned()),
            (11, t(300), "s".to_owned()),
            (12, t(200), "s".to_owned()),
            (13, t(900), "other".to_owned()),
        ];
        assert!(newest_claim(11, "s", &claims));
        assert!(!newest_claim(10, "s", &claims));
        assert!(!newest_claim(12, "s", &claims));
        // A process that ended is not in the snapshot and does not count.
        let rest: Vec<_> = claims.iter().filter(|c| c.0 != 11).cloned().collect();
        assert!(newest_claim(12, "s", &rest));
        // A different session is not a claim.
        assert!(newest_claim(13, "other", &claims));
        // Same start: the higher pid wins, so exactly one owns it.
        let tie = vec![(20, t(5), "u".to_owned()), (21, t(5), "u".to_owned())];
        assert!(newest_claim(21, "u", &tie) && !newest_claim(20, "u", &tie));
        // A pid the snapshot does not have keeps its session.
        assert!(newest_claim(99, "s", &claims));
    }

    #[test]
    fn waiting_and_labels() {
        let waiting = HashSet::from(["a1".to_owned()]);
        assert_eq!(State::Running.shown("a1", &waiting), State::Waiting);
        assert_eq!(State::Running.shown("a2", &waiting), State::Running);
        // A request left over from a subagent that ended does not make it wait.
        assert_eq!(State::Done.shown("a1", &waiting), State::Done);
        let all = [
            State::Running,
            State::Waiting,
            State::Done,
            State::Failed,
            State::Cancelled,
            State::Unknown,
        ];
        assert_eq!(
            all.map(State::label),
            [
                "running",
                "waiting",
                "done",
                "failed",
                "cancelled",
                "unknown"
            ]
        );
        assert_eq!(
            all.map(State::active),
            [true, true, false, false, false, false]
        );
        assert_eq!(
            all.map(State::ended),
            [false, false, true, true, true, false]
        );
    }

    #[cfg(unix)]
    #[test]
    fn reads_process_starts_in_one_call() {
        let me = std::process::id();
        // A process that already exited is left out.
        let mut child = std::process::Command::new("true").spawn().unwrap();
        child.wait().unwrap();
        let starts = process_starts(&[me, child.id()]);
        assert_eq!(starts.keys().copied().collect::<Vec<_>>(), [me]);
        assert!(starts[&me] <= SystemTime::now());
        assert!(process_starts(&[]).is_empty());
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
    fn nested_agents_follow_parent() {
        let dir = temp_dir("nested");
        let session = dir.join("s1.jsonl");
        fs::write(&session, "").unwrap();
        let subs = dir.join("s1").join("subagents");
        fs::create_dir_all(&subs).unwrap();
        let meta = [
            (
                "p",
                r#"{"agentType":"general-purpose","description":"부모","spawnDepth":1}"#,
            ),
            ("q", r#"{"agentType":"Explore","description":"다른 것"}"#),
            (
                "c",
                r#"{"agentType":"general-purpose","description":"자식","parentAgentId":"p","spawnDepth":2}"#,
            ),
        ];
        for (id, text) in meta {
            fs::write(subs.join(format!("agent-{id}.meta.json")), text).unwrap();
            // 띄운 순서가 파일 시각으로 갈리게 조금씩 띄운다.
            std::thread::sleep(Duration::from_millis(20));
        }
        let agents = list(&session, None);
        fs::remove_dir_all(&dir).unwrap();
        let ids: Vec<(&str, Option<&str>, u32)> = agents
            .iter()
            .map(|a| (a.id.as_str(), a.parent.as_deref(), a.depth))
            .collect();
        assert_eq!(ids, [("p", None, 1), ("c", Some("p"), 2), ("q", None, 1)]);
    }

    #[test]
    fn maps_session_by_process_start() {
        let t = |s: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        let procs = [(1, t(100)), (2, t(200)), (3, t(300))];
        let file = |s: u64, name: &str| (t(s), PathBuf::from(name));
        // 1이 띄운 뒤 2가 시작하기 전에 생긴 기록만 1의 것이다.
        assert_eq!(
            pick_by_start(1, &procs, vec![file(150, "a"), file(250, "b")]),
            Some(PathBuf::from("a"))
        );
        // 아직 아무것도 쓰지 않았으면, 나중에 시작한 다른 탭의 기록을 가져가지 않는다.
        assert_eq!(pick_by_start(1, &procs, vec![file(250, "b")]), None);
        // 이어 연 옛 세션(시작 전 기록)은 고르지 않는다.
        assert_eq!(pick_by_start(3, &procs, vec![file(50, "old")]), None);
        // 둘 이상이면 가리지 않는다.
        assert_eq!(
            pick_by_start(3, &procs, vec![file(310, "x"), file(320, "y")]),
            None
        );
        // 거의 같이 시작한 두 프로세스는 어느 쪽 기록인지 모른다.
        let close = [(1, t(100)), (2, t(101))];
        assert_eq!(pick_by_start(2, &close, vec![file(150, "a")]), None);
        assert_eq!(pick_by_start(1, &close, vec![file(150, "a")]), None);
        // `ps` 시각이 초 단위라 시작 바로 뒤에 쓴 기록도 받는다.
        assert_eq!(
            pick_by_start(2, &procs, vec![file(199, "now")]),
            Some(PathBuf::from("now"))
        );
    }

    #[test]
    fn parses_lsof_cwds() {
        let text = "p10\nfcwd\nn/w/a\np20\nfcwd\nn/w/b dir\n";
        assert_eq!(
            parse_lsof_cwds(text),
            [(10, PathBuf::from("/w/a")), (20, PathBuf::from("/w/b dir"))]
        );
    }

    fn codex_meta(id: &str, at: &str, spawn: Option<(&str, u32, Option<&str>)>) -> String {
        let source = match spawn {
            Some((parent, depth, nick)) => serde_json::json!({"subagent": {"thread_spawn": {
                "parent_thread_id": parent, "depth": depth,
                "agent_nickname": nick, "agent_role": "explorer"}}}),
            None => serde_json::json!("cli"),
        };
        serde_json::json!({"timestamp": at, "type": "session_meta", "payload": {
            "id": id, "timestamp": at, "cwd": "/w", "source": source,
            "base_instructions": {"text": "긴 지침"}}})
        .to_string()
    }

    fn turn(kind: &str) -> String {
        format!(r#"{{"type":"event_msg","payload":{{"type":"{kind}","turn_id":"t"}}}}"#)
    }

    #[test]
    fn lists_codex_subagents() {
        let dir = temp_dir("codex");
        let day = dir.join("sessions/2020/01/01");
        fs::create_dir_all(&day).unwrap();
        let write = |name: &str, lines: &[String]| {
            let path = day.join(format!("rollout-2020-01-01T00-00-00-{name}.jsonl"));
            fs::write(&path, lines.join("\n") + "\n").unwrap();
            path
        };
        let root = write(
            "root",
            &[codex_meta("root", "2020-01-01T00:00:00.000Z", None)],
        );
        let prompt = r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"로그인 버그 찾아"}]}}"#;
        let worker = write(
            "c1",
            &[
                codex_meta(
                    "c1",
                    "2020-01-01T00:00:01.000Z",
                    Some(("root", 1, Some("Euler"))),
                ),
                prompt.into(),
                turn("task_started"),
            ],
        );
        write(
            "c2",
            &[
                codex_meta("c2", "2020-01-01T00:00:03.000Z", Some(("root", 1, None))),
                prompt.into(),
                turn("task_started"),
                turn("task_complete"),
            ],
        );
        write(
            "c3",
            &[
                codex_meta("c3", "2020-01-01T00:00:02.000Z", Some(("c1", 2, None))),
                turn("task_started"),
                turn("turn_aborted"),
            ],
        );
        // 다른 세션이 띄운 것은 넣지 않는다.
        write(
            "x",
            &[codex_meta(
                "x",
                "2020-01-01T00:00:01.000Z",
                Some(("other", 1, None)),
            )],
        );
        let agents = list(&root, idle(SystemTime::UNIX_EPOCH));
        let rows: Vec<(&str, &str, Option<&str>, u32, State)> = agents
            .iter()
            .map(|a| {
                (
                    a.id.as_str(),
                    a.name.as_str(),
                    a.parent.as_deref(),
                    a.depth,
                    a.state,
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("c1", "Euler", None, 1, State::Running),
                ("c3", "explorer", Some("c1"), 2, State::Cancelled),
                ("c2", "로그인 버그 찾아", None, 1, State::Done),
            ]
        );
        assert_eq!(agents[0].kind, "explorer");
        // 일을 다 하면 완료로 바뀐다.
        let mut text = fs::read_to_string(&worker).unwrap();
        text.push_str(&(turn("task_complete") + "\n"));
        fs::write(&worker, &text).unwrap();
        let done = agent(&worker, idle(SystemTime::UNIX_EPOCH));
        assert_eq!(done.unwrap().state, State::Done);
        // More work starts a new turn; an error in it fails the turn even when it then completes.
        text.push_str(&(turn("task_started") + "\n"));
        fs::write(&worker, &text).unwrap();
        assert_eq!(
            agent(&worker, idle(SystemTime::UNIX_EPOCH)).unwrap().state,
            State::Running
        );
        // The Codex process is gone (or another one resumed the session later): not running.
        assert_eq!(agent(&worker, None).unwrap().state, State::Unknown);
        let later = busy(SystemTime::now() + Duration::from_secs(60));
        assert_eq!(agent(&worker, later).unwrap().state, State::Unknown);
        text.push_str(&(turn("error") + "\n" + &turn("task_complete") + "\n"));
        fs::write(&worker, &text).unwrap();
        let failed = agent(&worker, idle(SystemTime::UNIX_EPOCH));
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(failed.unwrap().state, State::Failed);
    }

    #[test]
    fn reads_codex_progress() {
        let dir = temp_dir("codex-log");
        let path = dir.join("rollout-2020-01-01T00-00-00-c1.jsonl");
        let lines = [
            codex_meta("c1", "2020-01-01T00:00:01.000Z", Some(("root", 1, None))),
            r##"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"# AGENTS.md instructions for /w"}]}}"##.into(),
            r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>x</environment_context>"}]}}"#.into(),
            r#"{"type":"response_item","payload":{"type":"message","role":"developer","content":[{"type":"input_text","text":"규칙"}]}}"#.into(),
            r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"테스트 고쳐"}]}}"#.into(),
            r#"{"type":"response_item","payload":{"type":"reasoning","summary":[]}}"#.into(),
            r#"{"type":"response_item","payload":{"type":"function_call","name":"exec_command","arguments":"{\"cmd\":\"cargo test\\n--all\",\"workdir\":\"/w\"}","call_id":"a"}}"#.into(),
            r#"{"type":"response_item","payload":{"type":"function_call_output","call_id":"a","output":"Chunk ID: 1\nWall time: 0.1 seconds\nProcess exited with code 101\nOutput:\nfailed\n1\n2\n3"}}"#.into(),
            r#"{"type":"response_item","payload":{"type":"function_call","name":"shell","arguments":"{\"command\":[\"bash\",\"-lc\",\"ls\"]}","call_id":"b"}}"#.into(),
            r#"{"type":"response_item","payload":{"type":"function_call_output","call_id":"b","output":"Process exited with code 0\nOutput:\nok"}}"#.into(),
            r#"{"type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","input":"*** Begin Patch\n*** Update File: src/a.rs\n@@","call_id":"c"}}"#.into(),
            r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"다 고쳤다"}]}}"#.into(),
            turn("task_complete"),
        ];
        fs::write(&path, lines.join("\n")).unwrap();
        let entries = log(&path);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            entries,
            vec![
                Entry::Prompt("테스트 고쳐".into()),
                Entry::Tool {
                    name: "exec_command".into(),
                    summary: "cargo test".into()
                },
                Entry::Result {
                    lines: vec!["failed".into(), "1".into(), "2".into()],
                    more: 1,
                    failed: true
                },
                Entry::Tool {
                    name: "shell".into(),
                    summary: "bash -lc ls".into()
                },
                Entry::Result {
                    lines: vec!["ok".into()],
                    more: 0,
                    failed: false
                },
                Entry::Tool {
                    name: "apply_patch".into(),
                    summary: "*** Update File: src/a.rs".into()
                },
                Entry::Text("다 고쳤다".into()),
            ]
        );
    }

    /// The parent's conversation in front of a sub-agent's own part is neither its name nor its
    /// progress, and is not counted as a cut-off part of it when it is long.
    #[test]
    fn codex_subagent_leaves_out_the_parents_conversation() {
        let dir = temp_dir("codex-copy");
        let path = dir.join("rollout-2020-01-01T00-00-00-c1.jsonl");
        let mut meta: Value =
            serde_json::from_str(&codex_meta("c1", "2020-01-01T00:00:01.000Z", Some(("root", 1, None)))).unwrap();
        meta["ordinal"] = 0.into();
        meta["payload"]["subagent_history_start_ordinal"] = 3.into();
        let item = |ordinal: u64, payload: Value| {
            serde_json::json!({"ordinal": ordinal, "type": "response_item", "payload": payload})
        };
        let message = |role: &str, text: &str| {
            serde_json::json!({"type": "message", "role": role, "content": [{"type": "input_text", "text": text}]})
        };
        let task = "Message Type: NEW_TASK\nTask name: /root/tests\nSender: /root\nPayload:\nFix the tests";
        let long = "x".repeat(usize::try_from(LOG_TAIL).unwrap());
        let lines = [
            meta,
            item(1, message("user", &long)),
            item(2, message("user", "Release it")),
            item(3, serde_json::json!({"type": "agent_message", "content": [{"type": "input_text", "text": task}]})),
            item(4, message("assistant", "Fixed")),
        ];
        fs::write(&path, lines.map(|l| l.to_string()).join("\n")).unwrap();
        let (entries, agent) = (log(&path), agent(&path, None));
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(entries, [Entry::Prompt("Fix the tests".into()), Entry::Text("Fixed".into())]);
        assert_eq!(agent.unwrap().name, "Fix the tests");
    }

    #[test]
    fn labels_elapsed() {
        assert_eq!(elapsed_label(Duration::from_secs(12)), "12초");
        assert_eq!(elapsed_label(Duration::from_secs(185)), "3분 5초");
        assert_eq!(elapsed_label(Duration::from_secs(4_800)), "1시간 20분");
    }
}
