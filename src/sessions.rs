//! Reads the session records Claude Code and Codex keep. Other agents: `agent_files`.
//!
//! Claude Code: `~/.claude/projects/<경로를 '-'로 바꾼 이름>/<세션>.jsonl`
//! Codex: `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` (첫 줄 `session_meta`에 cwd).
//! 오래된 Codex 기록은 `.jsonl.zst`로 압축된다.
//!
//! 터미널에서 도는 Claude Code는 `<설정 폴더>/sessions/<pid>.json`에 자기 세션 번호를 남긴다.
//! 복원·사용량은 이것을 먼저 쓰고, 없을 때만 그 폴더의 최근 대화 기록으로 어림한다.
//! `claude -p`·SDK가 남긴 기록과 `codex exec` 기록은 어림할 때 빼고 목록에도 넣지 않는다.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;

use crate::i18n::{tr, tr_args};

const MAX_SESSIONS: usize = 50;
const TITLE_CHARS: usize = 80;
/// Claude Code 기록은 수백 MB가 되기도 한다. 목록에는 앞부분과 끝부분만 읽는다.
const HEAD_LINES: usize = 64;
const HEAD_BYTES: usize = 4 << 20;
const TITLE_TAIL: u64 = 256 << 10;
/// Claude Code가 프로젝트 폴더 이름을 자르는 길이. 넘으면 뒤에 해시를 붙인다.
const PROJECT_NAME_MAX: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Agent {
    Claude,
    Codex,
}

impl Agent {
    pub fn label(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code",
            Agent::Codex => "Codex",
        }
    }
}

#[derive(Clone)]
pub struct Session {
    /// The agent's ID in `agent_cli::ALL`.
    pub agent: &'static str,
    pub title: String,
    pub workspace: String,
    pub branch: Option<String>,
    pub modified: SystemTime,
    /// 메시지 수. 기록이 커서 다 읽지 않는 Claude Code는 None.
    pub messages: Option<usize>,
    /// 도구가 붙인 세션 번호. 이어서 열 때 쓴다.
    pub id: String,
    /// 세션을 시작한 폴더.
    pub cwd: PathBuf,
}

impl Session {
    /// The line that resumes this session in a terminal. `None` for an ID the shell or the agent
    /// could misread. An agent without session IDs continues its latest session.
    #[allow(dead_code)] // cozzle-cli shares this module and lists no sessions.
    pub fn resume_command(&self) -> Option<String> {
        let cli = crate::agent_cli::by_id(self.agent)?;
        if cli.resume_id.is_empty() {
            return cli.resume_command();
        }
        (safe_id(&self.id) && !self.id.starts_with('-'))
            .then(|| cli.resume_session_command(Some(&self.id)))?
    }
}

pub fn load(roots: &[PathBuf]) -> Vec<Session> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    let mut sessions: Vec<Session> = roots
        .iter()
        .flat_map(|root| claude_sessions(&home, root))
        .chain(codex_sessions(&codex_dir(&home), roots))
        .collect();
    sessions.sort_by_key(|s| std::cmp::Reverse(s.modified));
    let mut kept = HashMap::new();
    sessions.retain(|s| {
        let n: &mut usize = kept.entry(s.agent).or_default();
        *n += 1;
        *n <= MAX_SESSIONS
    });
    sessions
}

/// 다시 켤 때 이어서 열 세션 번호. Claude Code는 터미널 앞 프로세스 `pid`가 남긴 세션을 먼저 쓴다.
#[cfg(test)]
pub fn resume_id(agent: Agent, pid: Option<u32>, cwd: &Path) -> Option<String> {
    own_resume_id(agent, pid, &|_, _| true).unwrap_or_else(|| latest_id(agent, cwd))
}

/// The session the tab's own Claude Code process reports: `Some` decides (`Some(None)`: nothing
/// to resume), `None` when the process left no session file and the folder's latest is the guess.
/// `owns(pid, id)` says whether that process owns the session (several can report one).
fn own_resume_id(
    agent: Agent,
    pid: Option<u32>,
    owns: &dyn Fn(u32, &str) -> bool,
) -> Option<Option<String>> {
    if agent != Agent::Claude {
        return None;
    }
    let pid = pid?;
    let info = claude_pid_info(pid)?;
    // 세션 정보가 있으면 그 세션만 믿는다. 아직 기록이 없거나 다른 프로세스가 가진 세션이면 이어 열 것도 없다.
    let cwd = info["cwd"].as_str().map(PathBuf::from).unwrap_or_default();
    Some(
        claude_pid_session(&info, &cwd)
            .filter(|p| p.is_file())
            .and_then(|p| Some(p.file_stem()?.to_string_lossy().into_owned()))
            .filter(|id| owns(pid, id)),
    )
}

/// Session ids to resume for several tabs (agent, foreground pid, folder), one per tab.
/// One id goes to one tab only, or the restarted tabs would all open the same session: ids the
/// tabs' own processes report come first, then the folder's latest session for each tab that
/// has none, while no other tab took it.
pub fn resume_ids(
    tabs: &[(Agent, Option<u32>, &Path)],
    owns: &dyn Fn(u32, &str) -> bool,
) -> Vec<Option<String>> {
    let found = tabs
        .iter()
        .map(
            |(agent, pid, cwd)| match own_resume_id(*agent, *pid, owns) {
                Some(id) => (true, id),
                None => (false, latest_id(*agent, cwd)),
            },
        )
        .collect();
    assign_resume(found)
}

/// `found` is (reported by the tab's own process, id) per tab.
fn assign_resume(found: Vec<(bool, Option<String>)>) -> Vec<Option<String>> {
    let mut taken = std::collections::HashSet::new();
    let mut out = vec![None; found.len()];
    for own in [true, false] {
        for (i, (mine, id)) in found.iter().enumerate() {
            if *mine == own
                && let Some(id) = id
                && taken.insert(id.clone())
            {
                out[i] = Some(id.clone());
            }
        }
    }
    out
}

/// 이 폴더에서 가장 최근에 쓴 대화형 세션 번호.
pub fn latest_id(agent: Agent, cwd: &Path) -> Option<String> {
    let path = latest_file(agent, cwd)?;
    match agent {
        Agent::Claude => Some(path.file_stem()?.to_string_lossy().into_owned()),
        Agent::Codex => {
            let meta = json_lines(&path).next()?;
            meta.pointer("/payload/id")?.as_str().map(str::to_owned)
        }
    }
}

/// 이 폴더에서 가장 최근에 고친 대화형 세션 기록 파일.
/// `claude -p`·SDK 기록과 `codex exec` 기록은 뺀다.
pub fn latest_file(agent: Agent, cwd: &Path) -> Option<PathBuf> {
    let home = home_dir()?;
    let files = match agent {
        Agent::Claude => claude_files(&claude_project_dir(&claude_dir(&home), cwd)),
        Agent::Codex => {
            let mut files = Vec::new();
            collect_jsonl(&codex_dir(&home).join("sessions"), &mut files);
            files
        }
    };
    let mut files: Vec<(SystemTime, PathBuf)> = files
        .into_iter()
        .filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p)))
        .collect();
    files.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    // 새것부터 앞부분만 읽어 보므로 보통 한두 개에서 끝난다.
    files.into_iter().map(|(_, p)| p).find(|p| match agent {
        Agent::Claude => claude_interactive(p),
        Agent::Codex => json_lines(p).next().is_some_and(|meta| {
            codex_interactive(&meta) && meta_cwd(&meta).is_some_and(|c| c == cwd)
        }),
    })
}

/// `<설정 폴더>/sessions/<pid>.json`. 그 pid가 Claude Code일 때만 있다.
pub fn claude_pid_info(pid: u32) -> Option<Value> {
    let claude = claude_dir(&home_dir()?);
    let text = fs::read_to_string(claude.join("sessions").join(format!("{pid}.json"))).ok()?;
    serde_json::from_str(&text).ok()
}

/// No other claim on `id` started after `pid` (`claims`: pid, start, session id). Several live
/// Claude Code processes can report one session (the same `--resume` id in several terminals); only
/// the one started last owns it. A pid missing from `claims` cannot be judged and keeps its session.
pub fn newest_claim(pid: u32, id: &str, claims: &[(u32, SystemTime, String)]) -> bool {
    let Some(me) = claims
        .iter()
        .find(|(p, ..)| *p == pid)
        .map(|(_, at, _)| (*at, pid))
    else {
        return true;
    };
    !claims
        .iter()
        .any(|(p, at, sid)| *p != pid && sid == id && (*at, *p) > me)
}

/// Whether a newer live Claude Code process owns session `id` than the caller (`pids`: the
/// hook's or status line's candidates for the Claude Code that ran it). The per-session files
/// cozzle keeps then belong to that one: an older process resumed on the same id must not
/// overwrite them, or its events land on the owner's tab and the owner's on its own.
#[allow(dead_code)] // used by cozzle-cli, which shares this module
pub fn superseded(id: &str, pids: &[u32], alive: impl Fn(u32) -> bool) -> bool {
    home_dir().is_some_and(|home| {
        superseded_in(&claude_dir(&home).join("sessions"), id, pids, alive)
    })
}

#[allow(dead_code)] // used by cozzle-cli, which shares this module
fn superseded_in(dir: &Path, id: &str, pids: &[u32], alive: impl Fn(u32) -> bool) -> bool {
    // Only `<pid>.json`: the folder also holds key files that must never be read.
    let claims: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let pid: u32 = name.to_str()?.strip_suffix(".json")?.parse().ok()?;
            let info: Value = serde_json::from_slice(&fs::read(entry.path()).ok()?).ok()?;
            let start = SystemTime::UNIX_EPOCH + Duration::from_millis(info["startedAt"].as_u64()?);
            (info["sessionId"] == id && alive(pid)).then(|| (pid, start, id.to_owned()))
        })
        .collect();
    pids.iter()
        .any(|p| claims.iter().any(|c| c.0 == *p) && !newest_claim(*p, id, &claims))
}

/// 그 pid(또는 그 아래 프로세스)의 Codex가 열어 둔 세션 기록. Codex는 세션 내내 기록 파일을 열어 둔다.
/// 실행 파일을 감싼 프로세스가 앞에 설 수 있어 아래 프로세스까지 본다.
pub fn codex_pid_session(pid: u32) -> Option<PathBuf> {
    // Each lookup runs ps and lsof, and several panels ask for the same pid every tick.
    // ponytail: a short per-pid cache; a new record (`/new`) shows within `FRESH`.
    const FRESH: Duration = Duration::from_secs(3);
    type Found = HashMap<u32, (std::time::Instant, Option<PathBuf>)>;
    static FOUND: std::sync::Mutex<Option<Found>> = std::sync::Mutex::new(None);
    let lock = || {
        FOUND
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let now = std::time::Instant::now();
    if let Some((_, path)) = lock()
        .as_ref()
        .and_then(|found| found.get(&pid))
        .filter(|(at, _)| now.duration_since(*at) < FRESH)
    {
        return path.clone();
    }
    let sessions = codex_dir(&home_dir()?).join("sessions");
    let path = pid_rollout(pid, &sessions);
    let mut found = lock();
    let found = found.get_or_insert_default();
    found.retain(|_, (at, _)| now.duration_since(*at) < FRESH);
    found.insert(pid, (now, path.clone()));
    path
}

fn pid_rollout(pid: u32, sessions: &Path) -> Option<PathBuf> {
    let sessions = dunce::canonicalize(sessions).ok()?;
    open_files(&with_children(pid))
        .into_iter()
        .filter(|p| p.starts_with(&sessions) && is_rollout(p))
        .max_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok())
}

pub fn is_rollout(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "jsonl")
        && path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("rollout-"))
}

/// pid와 그 아래 모든 프로세스.
fn with_children(pid: u32) -> Vec<u32> {
    let table = crate::background::command("ps")
        .args(["-A", "-o", "pid=,ppid="])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let pairs: Vec<(u32, u32)> = table
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace().map(|w| w.parse().ok());
            Some((w.next()??, w.next()??))
        })
        .collect();
    descendants(pid, &pairs)
}

fn descendants(pid: u32, pairs: &[(u32, u32)]) -> Vec<u32> {
    let mut out = vec![pid];
    let mut i = 0;
    while let Some(&parent) = out.get(i) {
        out.extend(
            pairs
                .iter()
                .filter(|(_, pp)| *pp == parent)
                .map(|(p, _)| *p),
        );
        i += 1;
    }
    out
}

/// 프로세스들이 열어 둔 파일. Linux는 `/proc`, 그 밖은 `lsof`.
fn open_files(pids: &[u32]) -> Vec<PathBuf> {
    if cfg!(target_os = "linux") {
        return pids
            .iter()
            .flat_map(|pid| {
                fs::read_dir(format!("/proc/{pid}/fd"))
                    .into_iter()
                    .flatten()
            })
            .flatten()
            .filter_map(|e| fs::read_link(e.path()).ok())
            .collect();
    }
    let list = pids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    crate::background::command("lsof")
        .args(["-n", "-P", "-a", "-p", &list, "-Fn"])
        .output()
        .map(|o| parse_lsof(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

/// `lsof -Fn` 출력에서 파일 이름(`n`으로 시작하는 줄).
fn parse_lsof(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|l| l.strip_prefix('n'))
        .filter(|n| n.starts_with('/'))
        .map(PathBuf::from)
        .collect()
}

/// 세션 정보가 가리키는 기록 파일. 폴더 이름을 바꾸는 설정이 있어도 찾게,
/// 계산한 자리에 없으면 `projects/*/<세션>.jsonl`을 찾아본다.
pub fn claude_pid_session(info: &Value, cwd: &Path) -> Option<PathBuf> {
    let path = claude_own_session(info, cwd)?;
    if path.is_file() {
        return Some(path);
    }
    let file = path.file_name()?.to_owned();
    fs::read_dir(claude_dir(&home_dir()?).join("projects"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join(&file))
        .find(|p| p.is_file())
        .or(Some(path))
}

/// Where the session info's transcript belongs (the project folder of its `cwd`), without searching other folders.
pub fn claude_own_session(info: &Value, cwd: &Path) -> Option<PathBuf> {
    let id = info["sessionId"].as_str().filter(|id| safe_id(id))?;
    let dir = info["cwd"].as_str().map_or(cwd, Path::new);
    Some(claude_project_dir(&claude_dir(&home_dir()?), dir).join(format!("{id}.jsonl")))
}

/// 프로세스의 실행 인자(공백으로 나눈 것). 세션 번호처럼 공백이 없는 값을 찾는 데만 쓴다.
pub fn process_args(pid: u32) -> Option<Vec<String>> {
    let out = crate::background::command("ps")
        .args(["-o", "args=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let args: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
    (!args.is_empty()).then_some(args)
}

/// Claude Code 실행 인자의 세션 번호(`--resume <id>`, `-r <id>`, `--resume=<id>`, `--session-id <id>`).
pub fn claude_arg_session(args: &[String]) -> Option<String> {
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let value = match arg.as_str() {
            "--resume" | "-r" | "--session-id" => it.next().map(String::as_str),
            other => other
                .strip_prefix("--resume=")
                .or_else(|| other.strip_prefix("--session-id=")),
        };
        if let Some(id) = value.filter(|id| safe_id(id) && !id.starts_with('-')) {
            return Some(id.to_owned());
        }
    }
    None
}

/// 셸에 그대로 넣어도 되는 세션 번호.
pub fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// 프로세스 이름이나 인자 하나가 가리키는 에이전트.
/// `claude`·`codex` 실행 파일, 또는 Claude Code 네이티브 설치본 `.../claude/versions/<버전>`.
pub fn agent_of_word(word: &str) -> Option<Agent> {
    let path = Path::new(word);
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let mut parents = path.ancestors().skip(1).filter_map(Path::file_name);
    let native_claude = parents.next().is_some_and(|p| p == "versions")
        && parents.next().is_some_and(|p| p == "claude");
    match name.as_str() {
        "claude" => Some(Agent::Claude),
        "codex" => Some(Agent::Codex),
        _ if native_claude => Some(Agent::Claude),
        _ => None,
    }
}

/// Wraps text in single quotes so a shell reads it as one literal word.
pub fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

pub fn workspace_name(root: &Path) -> String {
    root.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Claude Code 설정·기록 폴더. Claude Code처럼 `CLAUDE_CONFIG_DIR`가 있으면 그것을 쓴다.
pub fn claude_dir(home: &Path) -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| home.join(".claude"), PathBuf::from)
}

/// 관리자가 까는 Claude Code 정책 설정 폴더. 사용자 설정보다 앞선다.
pub fn claude_managed_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        PathBuf::from("/Library/Application Support/ClaudeCode")
    } else if cfg!(windows) {
        PathBuf::from(r"C:\Program Files\ClaudeCode")
    } else {
        PathBuf::from("/etc/claude-code")
    }
}

/// 정책 설정 파일들. `managed-settings.json`과 `managed-settings.d/*.json`(이름 순).
pub fn claude_managed_settings() -> Vec<PathBuf> {
    let dir = claude_managed_dir();
    let mut drop_ins: Vec<PathBuf> = fs::read_dir(dir.join("managed-settings.d"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    drop_ins.sort();
    std::iter::once(dir.join("managed-settings.json"))
        .chain(drop_ins)
        .filter(|p| p.is_file())
        .collect()
}

/// `cozzle statusline`이 Claude Code 상태 값을 세션마다 남기는 폴더.
/// `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/<세션 id>.json`
pub fn statusline_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_STATE_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|h| h.join(".local/state")))
        .map(|d| d.join("cozzle/agents"))
}

/// Key in a saved status with when each window of `rate_limits` got its value (`stamp_limits`).
#[allow(dead_code)] // Not every program that shares this module uses it.
pub const LIMITS_AT: &str = "cozzle_limits_at";

/// Notes in `status`, about to be saved, since when each window has its value. `before` is what the session saved
/// last, with when. The time of the file does not tell: an idle session saves its old values again.
#[allow(dead_code)] // Only cozzle-cli uses it.
pub fn stamp_limits(status: &mut Value, before: Option<(&Value, u64)>, now: u64) {
    let Some(limits) = status["rate_limits"].as_object() else {
        return;
    };
    let at = |key: &String, limit: &Value| {
        let (old, saved) = before.filter(|(old, _)| old["rate_limits"][key] == *limit)?;
        Some(old[LIMITS_AT][key].as_u64().unwrap_or(saved))
    };
    let stamps = limits.iter().map(|(key, limit)| (key.clone(), at(key, limit).unwrap_or(now).into()));
    status[LIMITS_AT] = Value::Object(stamps.collect());
}

/// Codex 설정·기록 폴더. Codex처럼 `CODEX_HOME`이 있으면 그것을 쓴다.
pub fn codex_dir(home: &Path) -> PathBuf {
    std::env::var_os("CODEX_HOME")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| home.join(".codex"), PathBuf::from)
}

/// Claude Code는 영문자·숫자가 아닌 글자를 모두 '-'로 바꿔 폴더 이름을 만든다.
/// 200자를 넘으면 잘라서 해시를 붙이는데, 해시는 내부 구현이라 따라 하지 않고 앞 200자가 같은 폴더를 찾는다.
/// 설정 폴더를 바꿔 쓰면서 `CLAUDE_CODE_PROJECT_DIR_NAME`을 주면 Claude Code가 그 이름을 쓴다.
pub fn claude_project_dir(claude: &Path, root: &Path) -> PathBuf {
    let projects = claude.join("projects");
    if std::env::var_os("CLAUDE_CONFIG_DIR").is_some()
        && let Some(name) = std::env::var("CLAUDE_CODE_PROJECT_DIR_NAME")
            .ok()
            .filter(|n| n.len() <= 64 && safe_id(n))
    {
        return projects.join(name);
    }
    project_dir_in(&projects, root)
}

pub fn project_dir_in(projects: &Path, root: &Path) -> PathBuf {
    let encoded: String = root
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    if encoded.chars().count() <= PROJECT_NAME_MAX {
        return projects.join(encoded);
    }
    let prefix: String = encoded.chars().take(PROJECT_NAME_MAX).collect::<String>() + "-";
    fs::read_dir(projects)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with(&prefix))
        })
        .unwrap_or_else(|| projects.join(prefix))
}

/// 프로젝트 폴더 안의 세션 기록. 이름이 세션 번호(UUID)인 것만 받는다.
/// `<세션>.orphaned-<시각>-<꼬리>.jsonl` 같은 곁가지 기록은 뺀다.
fn claude_files(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "jsonl")
                && path
                    .file_stem()
                    .is_some_and(|stem| is_uuid(&stem.to_string_lossy()))
        })
        .collect()
}

fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// 이 폴더의 대화형 세션 기록과 처음 쓰인 시각(시각이 붙은 첫 줄). 앞부분만 읽는다.
pub fn claude_session_starts(cwd: &Path) -> Vec<(SystemTime, PathBuf)> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    claude_files(&claude_project_dir(&claude_dir(&home), cwd))
        .into_iter()
        .filter_map(|path| {
            let head = head_lines(&path);
            if sdk_entry(&head) {
                return None;
            }
            let at = head
                .iter()
                .find_map(|v| v["timestamp"].as_str())
                .and_then(parse_time)?;
            Some((at, path))
        })
        .collect()
}

/// 사람이 터미널에서 연 세션인지. `claude -p`·SDK 기록은 `entrypoint`가 `sdk-…`다.
/// 표시가 없는 옛 기록은 대화형으로 본다.
fn claude_interactive(path: &Path) -> bool {
    !sdk_entry(&head_lines(path))
}

fn sdk_entry(head: &[Value]) -> bool {
    head.iter()
        .find_map(|v| v["entrypoint"].as_str())
        .is_some_and(|entry| entry.starts_with("sdk"))
}

/// 기록 앞부분의 JSON 줄들. 줄 수와 바이트를 함께 제한한다.
pub fn head_lines(path: &Path) -> Vec<Value> {
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    let mut read = 0;
    // Cap the bytes read too: `lines` would read a huge first line whole before `take_while` sees it.
    BufReader::new(file.take(HEAD_BYTES as u64))
        .lines()
        .map_while(Result::ok)
        .take(HEAD_LINES)
        .take_while(|line| {
            read += line.len();
            read <= HEAD_BYTES
        })
        .filter_map(|line| serde_json::from_str(&line).ok())
        .collect()
}

/// 기록 끝부분에서 마지막으로 붙은 제목.
fn claude_tail_title(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TITLE_TAIL)))
        .ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    let lines: Vec<Value> = String::from_utf8_lossy(&bytes)
        .lines()
        .rev()
        .filter(|l| l.contains("-title\""))
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    claude_title(&lines)
}

/// 사용자가 붙인 이름(`custom-title`)이 자동 제목(`ai-title`)보다 앞선다. 앞의 줄이 이긴다.
fn claude_title(lines: &[Value]) -> Option<String> {
    [("custom-title", "customTitle"), ("ai-title", "aiTitle")]
        .iter()
        .find_map(|(kind, key)| {
            lines
                .iter()
                .find(|v| v["type"] == *kind)
                .and_then(|v| v[*key].as_str())
                .and_then(prompt_title)
        })
}

fn claude_sessions(home: &Path, root: &Path) -> Vec<Session> {
    claude_files(&claude_project_dir(&claude_dir(home), root))
        .iter()
        .filter_map(|path| read_claude(path, root))
        .collect()
}

/// 앞부분에서 첫 사용자 메시지·브랜치를, 끝부분에서 제목을 읽는다. 기록 전체는 읽지 않는다.
fn read_claude(path: &Path, root: &Path) -> Option<Session> {
    let modified = fs::metadata(path).and_then(|m| m.modified()).ok()?;
    let head = head_lines(path);
    if sdk_entry(&head) {
        return None;
    }
    let first = head.iter().find_map(|value| {
        if value["type"] != "user" {
            return None;
        }
        let title = prompt_title(value.pointer("/message/content")?.as_str()?)?;
        Some((title, value["gitBranch"].as_str().map(str::to_owned)))
    });
    let title = claude_tail_title(path)
        .or_else(|| claude_title(&head))
        .or_else(|| first.as_ref().map(|(t, _)| t.clone()))?;
    Some(Session {
        agent: crate::agent_cli::CLAUDE,
        title,
        workspace: workspace_name(root),
        branch: first.and_then(|(_, b)| b).filter(|b| b != "HEAD"),
        modified,
        messages: None,
        id: path.file_stem()?.to_string_lossy().into_owned(),
        cwd: root.to_path_buf(),
    })
}

fn codex_sessions(codex: &Path, roots: &[PathBuf]) -> Vec<Session> {
    let mut files = Vec::new();
    collect_jsonl(&codex.join("sessions"), &mut files);
    let names = codex_thread_names(codex);
    files
        .iter()
        .filter_map(|path| read_codex(path, roots, &names))
        .collect()
}

/// `session_index.jsonl`의 세션 번호 → 이름. 같은 번호는 나중 줄이 이긴다.
fn codex_thread_names(codex: &Path) -> HashMap<String, String> {
    json_lines(&codex.join("session_index.jsonl"))
        .filter_map(|v| {
            let name = prompt_title(v["thread_name"].as_str()?)?;
            Some((v["id"].as_str()?.to_owned(), name))
        })
        .collect()
}

/// `codex exec`가 남긴 비대화형 기록이 아닌지.
fn codex_interactive(meta: &Value) -> bool {
    let payload = &meta["payload"];
    payload["source"] != "exec" && payload["originator"] != "codex_exec"
}

/// Tells a Codex sub-agent's own lines from the parent's conversation, which Codex copies in front
/// of them and marks in the first line (`meta`). Without that mark every line is its own.
pub fn codex_own(meta: &Value) -> impl Fn(&Value) -> bool {
    let start = meta
        .pointer("/payload/subagent_history_start_ordinal")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    move |line| line["ordinal"].as_u64().is_none_or(|at| at >= start)
}

fn meta_cwd(meta: &Value) -> Option<PathBuf> {
    meta.pointer("/payload/cwd")?.as_str().map(PathBuf::from)
}

fn collect_jsonl(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_jsonl(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "jsonl")
            || path.to_string_lossy().ends_with(".jsonl.zst")
        {
            out.push(path);
        }
    }
}

fn read_codex(path: &Path, roots: &[PathBuf], names: &HashMap<String, String>) -> Option<Session> {
    let mut lines = json_lines(path);
    let meta = lines.next()?;
    if !codex_interactive(&meta) {
        return None;
    }
    let cwd = meta_cwd(&meta)?;
    let root = roots.iter().find(|root| cwd.starts_with(root))?;
    let file = fs::metadata(path).ok()?;
    let modified = file.modified().ok()?;
    let id = meta
        .pointer("/payload/id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    // Counting messages reads (and decompresses) the whole record, so do it once per file version.
    // ponytail: the cache keeps one entry per record ever listed; prune it if that ever matters.
    static SCANNED: VersionCache<(Option<String>, usize)> = VersionCache::new();
    let (first, messages) = SCANNED.get(path, &file, || codex_messages(lines.filter(codex_own(&meta))));
    let title = names.get(&id).cloned().or(first);
    Some(Session {
        agent: crate::agent_cli::CODEX,
        title: title?,
        workspace: workspace_name(root),
        branch: meta
            .pointer("/payload/git/branch")
            .and_then(Value::as_str)
            .map(str::to_string),
        modified,
        messages: Some(messages),
        id,
        cwd,
    })
}

/// Results of reading a file, kept per file version (length and modified time), so a record that
/// did not change is not read again.
// ponytail: one entry per file ever read; prune if that ever matters.
pub struct VersionCache<T>(std::sync::Mutex<Option<HashMap<PathBuf, (u64, Option<SystemTime>, T)>>>);

impl<T: Clone> VersionCache<T> {
    pub const fn new() -> Self {
        Self(std::sync::Mutex::new(None))
    }

    /// The cached value for this version of `path` (`meta` is its metadata), or `read` it.
    pub fn get(&self, path: &Path, meta: &fs::Metadata, read: impl FnOnce() -> T) -> T {
        let version = (meta.len(), meta.modified().ok());
        let lock = || self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let cached = lock()
            .as_ref()
            .and_then(|cache| cache.get(path))
            .filter(|(len, at, _)| (*len, *at) == version)
            .map(|(.., value)| value.clone());
        cached.unwrap_or_else(|| {
            let value = read();
            lock()
                .get_or_insert_default()
                .insert(path.to_path_buf(), (version.0, version.1, value.clone()));
            value
        })
    }
}

/// The first user message as a title, and the number of user and assistant messages.
fn codex_messages(lines: impl Iterator<Item = Value>) -> (Option<String>, usize) {
    let mut title = None;
    let mut messages = 0;
    for value in lines {
        if value.pointer("/payload/type").and_then(Value::as_str) != Some("message") {
            continue;
        }
        let role = value.pointer("/payload/role").and_then(Value::as_str);
        if !matches!(role, Some("user" | "assistant")) {
            continue;
        }
        let text = value
            .pointer("/payload/content/0/text")
            .and_then(Value::as_str);
        let Some(text) = text else { continue };
        if text.trim_start().starts_with('<') {
            continue;
        }
        messages += 1;
        if title.is_none() && role == Some("user") {
            title = prompt_title(text);
        }
    }
    (title, messages)
}

/// JSON 줄 기록을 앞에서부터 읽는다. `.zst`면 풀면서 읽는다.
pub fn json_lines(path: &Path) -> impl Iterator<Item = Value> {
    let zst = path.extension().is_some_and(|e| e == "zst");
    File::open(path)
        .ok()
        .and_then(|file| -> Option<Box<dyn Read>> {
            if zst {
                Some(Box::new(
                    ruzstd::decoding::StreamingDecoder::new(file).ok()?,
                ))
            } else {
                Some(Box::new(file))
            }
        })
        .map(BufReader::new)
        .into_iter()
        .flat_map(|reader| reader.lines().map_while(Result::ok))
        .filter_map(|line| serde_json::from_str(&line).ok())
}

/// 시스템이 끼워 넣은 `<...>` 메시지는 제목으로 쓰지 않는다.
pub fn prompt_title(text: &str) -> Option<String> {
    let line = text.trim().lines().next()?.trim();
    if line.is_empty() || line.starts_with('<') {
        return None;
    }
    Some(line.chars().take(TITLE_CHARS).collect())
}

/// `2026-11-28T13:35:48.123Z` 꼴(UTC)의 시각.
pub fn parse_time(text: &str) -> Option<SystemTime> {
    let num = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    if text.get(4..5)? != "-" || text.get(10..11)? != "T" {
        return None;
    }
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, min, sec) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let millis = match text.get(19..20) {
        Some(".") => {
            let frac: String = text[20..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            format!("{frac:0<3}").get(..3)?.parse::<u64>().ok()?
        }
        _ => 0,
    };
    // 그레고리력 날짜를 1970-01-01부터의 날 수로 바꾼다.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = u64::try_from(days * 86_400 + h * 3600 + min * 60 + sec).ok()?;
    Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs) + Duration::from_millis(millis))
}

pub fn time_ago(time: SystemTime) -> String {
    let secs = SystemTime::now()
        .duration_since(time)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    match secs {
        0..60 => tr("sessions.ago.now").into(),
        60..3_600 => tr_args("sessions.ago.mins", &[("n", &(secs / 60))]),
        3_600..86_400 => tr_args("sessions.ago.hours", &[("n", &(secs / 3_600))]),
        86_400..172_800 => tr("sessions.ago.yesterday").into(),
        _ => tr_args("sessions.ago.days", &[("n", &(secs / 86_400))]),
    }
}

/// Agent-format contract fixtures (`tests/fixtures/agents`), shared by every parser's tests.
/// The fixtures are sanitized copies of what the agent CLIs write; `docs/MAINTAINING.md` says how to refresh them.
#[cfg(test)]
#[allow(dead_code)] // Each binary uses a different subset.
pub mod fixtures {
    use std::path::{Path, PathBuf};

    use serde_json::Value;

    pub fn path(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/agents")
            .join(rel)
    }

    pub fn text(rel: &str) -> String {
        std::fs::read_to_string(path(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
    }

    pub fn json(rel: &str) -> Value {
        serde_json::from_str(&text(rel)).unwrap()
    }

    pub fn json_lines(rel: &str) -> Vec<Value> {
        text(rel)
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// Records a newer CLI might add: an unknown record type, and unknown event and item kinds
    /// inside the envelopes both CLIs use.
    pub const UNKNOWN_LINES: [&str; 3] = [
        r#"{"type":"future_record","futureField":{"nested":[1,"x"]},"timestamp":"2026-11-30T09:00:30.000Z"}"#,
        r#"{"type":"event_msg","payload":{"type":"future_event","futureField":true}}"#,
        r#"{"type":"response_item","payload":{"type":"future_item","futureField":true}}"#,
    ];

    /// `value` with an unknown field on it and on every object directly under it. Deeper objects
    /// are left alone: some are maps whose keys are data (file paths, limit names), not fields.
    pub fn with_unknown_field(value: &Value) -> Value {
        let mut value = value.clone();
        if let Some(object) = value.as_object_mut() {
            for child in object.values_mut() {
                if let Some(child) = child.as_object_mut() {
                    child.insert("futureField".into(), serde_json::json!({"nested": [1, "x"]}));
                }
            }
            object.insert("futureField".into(), serde_json::json!({"nested": [1, "x"]}));
        }
        value
    }

    /// A JSON-lines record as a newer CLI might write it: an unknown field on every record, and
    /// unknown records after every line (the first line keeps its place).
    pub fn with_unknowns(text: &str) -> String {
        let mut out = String::new();
        for line in text.lines() {
            let value: Value = serde_json::from_str(line).unwrap();
            out.push_str(&with_unknown_field(&value).to_string());
            out.push('\n');
            for unknown in UNKNOWN_LINES {
                out.push_str(unknown);
                out.push('\n');
            }
        }
        out
    }

    /// Writes `text` as `name` in a fresh temp folder for parsers that take a path.
    pub fn write_temp(tag: &str, name: &str, text: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cozzle-contract-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures;

    /// Contract: session records as Claude Code and Codex write them, and as a newer version
    /// might (unknown fields and records), list the same session.
    #[test]
    fn contract_session_records() {
        let root = Path::new("/work/example-app");
        let claude = "claude-code/session.jsonl";
        let codex = "codex/rollout-2026-11-30T09-00-00-019a0b1c-2d3e-7f40-8152-6374a5b6c7d8.jsonl";
        let names = codex_thread_names(&fixtures::path("codex"));
        assert_eq!(
            names["019a0b1c-2d3e-7f40-8152-6374a5b6c7d8"],
            "Leap year fix"
        );
        for unknowns in [false, true] {
            let text = |rel: &str| {
                let text = fixtures::text(rel);
                if unknowns { fixtures::with_unknowns(&text) } else { text }
            };
            let tag = if unknowns { "sessions-new" } else { "sessions" };
            let path = fixtures::write_temp(tag, "session.jsonl", &text(claude));
            assert!(claude_interactive(&path));
            let session = read_claude(&path, root).unwrap();
            assert_eq!(session.title, "Fix leap year date parsing");
            assert_eq!(session.branch.as_deref(), Some("feature/date-fix"));

            let name = Path::new(codex).file_name().unwrap().to_str().unwrap();
            let path = fixtures::write_temp(tag, name, &text(codex));
            let roots = [root.to_path_buf()];
            let session = read_codex(&path, &roots, &HashMap::new()).unwrap();
            assert_eq!(session.title, "Fix the failing date parsing test");
            assert_eq!(session.id, "019a0b1c-2d3e-7f40-8152-6374a5b6c7d8");
            assert_eq!(session.branch.as_deref(), Some("feature/date-fix"));
            assert_eq!(session.messages, Some(2));
            assert_eq!(
                read_codex(&path, &roots, &names).unwrap().title,
                "Leap year fix"
            );
            let _ = fs::remove_dir_all(path.parent().unwrap());
        }
        // A Codex sub-agent rollout has a structured `source`; it is still an interactive record.
        let sub_agent = "codex/subagent/rollout-2026-11-30T09-02-00-019a0b1d-0000-7000-8000-00000000a001.jsonl";
        let sub = fixtures::json_lines(sub_agent);
        assert!(codex_interactive(&sub[0]));
        // The parent's request in it must not list the parent's session a second time.
        let sub = read_codex(&fixtures::path(sub_agent), &[root.to_path_buf()], &HashMap::new());
        assert!(sub.is_none());
    }

    /// Contract: `<config>/sessions/<pid>.json` gives the session id, folder and start time.
    #[test]
    fn contract_pid_session_file() {
        let info = fixtures::json("claude-code/session-pid.json");
        let id = info["sessionId"].as_str().unwrap();
        assert!(safe_id(id));
        for info in [info.clone(), fixtures::with_unknown_field(&info)] {
            let dir = temp("pid-contract");
            fs::write(dir.join("41001.json"), info.to_string()).unwrap();
            let mut newer = info.clone();
            newer["startedAt"] = (info["startedAt"].as_u64().unwrap() + 1000).into();
            fs::write(dir.join("41002.json"), newer.to_string()).unwrap();
            assert!(superseded_in(&dir, id, &[41001], |_| true));
            assert!(!superseded_in(&dir, id, &[41002], |_| true));
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn older_process_on_a_shared_session_is_superseded() {
        let dir = std::env::temp_dir().join(format!("cozzle-superseded-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pid_file = |pid: u32, id: &str, at: u64| {
            let info = format!(r#"{{"pid":{pid},"sessionId":"{id}","startedAt":{at}}}"#);
            std::fs::write(dir.join(format!("{pid}.json")), info).unwrap();
        };
        // Three processes resumed on one session (the newest is 30), another on its own session.
        pid_file(10, "s", 1_000);
        pid_file(20, "s", 2_000);
        pid_file(30, "s", 3_000);
        pid_file(40, "t", 9_000);
        std::fs::write(dir.join("40.key"), "not json").unwrap();
        let live = |_| true;
        let check = |pids: &[u32]| super::superseded_in(&dir, "s", pids, live);
        // A hook runs with (claude pid, shell pid): only the newest process may write.
        assert!(!check(&[30, 31]));
        assert!(check(&[10, 11]));
        assert!(check(&[20, 20]));
        // Another session, or a caller without a pid file, is not judged.
        assert!(!super::superseded_in(&dir, "t", &[40], live));
        assert!(!check(&[99]));
        // A process that ended leaves its pid file behind; it does not own anything.
        assert!(!super::superseded_in(&dir, "s", &[20], |p| p != 30));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn claude_session_from_args() {
        let a = |s: &str| {
            super::claude_arg_session(&s.split(' ').map(str::to_owned).collect::<Vec<_>>())
        };
        assert_eq!(
            a("claude --settings {} --resume 3031c0fd-222b").as_deref(),
            Some("3031c0fd-222b")
        );
        assert_eq!(a("claude -r abc").as_deref(), Some("abc"));
        assert_eq!(a("claude --resume=abc").as_deref(), Some("abc"));
        assert_eq!(a("claude --session-id abc --print").as_deref(), Some("abc"));
        // 번호 없이 고르는 `--resume`, 위험한 값은 쓰지 않는다.
        assert_eq!(a("claude --resume --print"), None);
        assert_eq!(a("claude --resume a;b"), None);
        assert_eq!(a("claude --continue"), None);
        // Reading another process's arguments uses `ps`, which Windows does not have.
        #[cfg(unix)]
        assert!(!super::process_args(std::process::id()).unwrap().is_empty());
    }

    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cozzle-sessions-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn resume_command_refuses_unsafe_ids() {
        let mut session = Session {
            agent: crate::agent_cli::CLAUDE,
            title: String::new(),
            workspace: String::new(),
            branch: None,
            modified: SystemTime::UNIX_EPOCH,
            messages: None,
            id: "3031c0fd-222b".into(),
            cwd: PathBuf::new(),
        };
        assert_eq!(
            session.resume_command().unwrap(),
            "claude --resume 3031c0fd-222b\n"
        );
        session.id = "x; rm -rf ~".into();
        assert_eq!(session.resume_command(), None);
        session.agent = "codex";
        session.id = "019f".into();
        assert_eq!(session.resume_command().unwrap(), "codex resume 019f\n");
    }

    #[test]
    fn encodes_claude_project_dir() {
        let dir = claude_project_dir(
            Path::new("/h/.claude"),
            Path::new("/Users/me/dev/buzzle-workspace"),
        );
        assert_eq!(
            dir,
            PathBuf::from("/h/.claude/projects/-Users-me-dev-buzzle-workspace")
        );
    }

    #[test]
    fn finds_truncated_long_project_dir() {
        let projects = temp("long");
        let root = PathBuf::from(format!("/{}", "a".repeat(250)));
        let cut = format!("-{}", "a".repeat(199));
        fs::create_dir_all(projects.join(format!("{cut}-x1y2z3"))).unwrap();
        assert_eq!(
            project_dir_in(&projects, &root),
            projects.join(format!("{cut}-x1y2z3"))
        );
        let _ = fs::remove_dir_all(projects);
    }

    #[test]
    fn keeps_only_uuid_named_claude_logs() {
        let dir = temp("uuid");
        let id = "3031c0fd-222b-42bc-b61d-8e2423459ebb";
        for name in [
            format!("{id}.jsonl"),
            format!("{id}.orphaned-20261101-abc.jsonl"),
            format!("{id}.jsonl.superseded-1"),
        ] {
            fs::write(dir.join(name), "").unwrap();
        }
        assert_eq!(claude_files(&dir), vec![dir.join(format!("{id}.jsonl"))]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn claude_title_and_non_interactive() {
        let dir = temp("title");
        let path = dir.join("3031c0fd-222b-42bc-b61d-8e2423459ebb.jsonl");
        let lines = [
            r#"{"type":"user","entrypoint":"cli","gitBranch":"main","message":{"content":"첫 질문"}}"#,
            r#"{"type":"ai-title","aiTitle":"옛 제목"}"#,
            r#"{"type":"ai-title","aiTitle":"새 제목"}"#,
        ];
        fs::write(&path, lines.join("\n") + "\n").unwrap();
        let session = read_claude(&path, &dir).unwrap();
        assert_eq!(session.title, "새 제목");
        assert_eq!(session.branch.as_deref(), Some("main"));
        assert!(claude_interactive(&path));

        let custom = format!(
            "{}\n{}\n",
            lines.join("\n"),
            r#"{"type":"custom-title","customTitle":"내 이름"}"#
        );
        fs::write(&path, custom).unwrap();
        assert_eq!(read_claude(&path, &dir).unwrap().title, "내 이름");

        fs::write(
            &path,
            r#"{"type":"user","entrypoint":"sdk-cli","message":{"content":"hi"}}"#,
        )
        .unwrap();
        assert!(!claude_interactive(&path));
        assert!(read_claude(&path, &dir).is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn codex_skips_exec_and_uses_thread_name() {
        let dir = temp("codex");
        let meta = |source: &str| {
            format!(
                r#"{{"type":"session_meta","payload":{{"id":"t1","cwd":{},"source":"{source}"}}}}"#,
                serde_json::Value::from(dir.display().to_string())
            )
        };
        let line = r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"질문"}]}}"#;
        let path = dir.join("rollout-1.jsonl");
        fs::write(&path, format!("{}\n{line}\n", meta("cli"))).unwrap();
        let mut names = HashMap::new();
        let roots = [dir.clone()];
        assert_eq!(read_codex(&path, &roots, &names).unwrap().title, "질문");
        names.insert("t1".to_owned(), "이름".to_owned());
        let session = read_codex(&path, &roots, &names).unwrap();
        assert_eq!(
            (session.title.as_str(), session.messages),
            ("이름", Some(1))
        );
        let reads = std::cell::Cell::new(0);
        let cache = VersionCache::new();
        let read = |cache: &VersionCache<usize>| {
            let meta = fs::metadata(&path).unwrap();
            cache.get(&path, &meta, || {
                reads.set(reads.get() + 1);
                reads.get()
            })
        };
        assert_eq!((read(&cache), read(&cache)), (1, 1));
        // The message count is cached per file version; a grown record is counted again.
        fs::write(&path, format!("{}\n{line}\n{line}\n", meta("cli"))).unwrap();
        assert_eq!(read_codex(&path, &roots, &names).unwrap().messages, Some(2));
        assert_eq!(read(&cache), 2);
        fs::write(&path, format!("{}\n{line}\n", meta("exec"))).unwrap();
        assert!(read_codex(&path, &roots, &names).is_none());

        fs::write(
            dir.join("session_index.jsonl"),
            "{\"id\":\"t1\",\"thread_name\":\"a\"}\n{\"id\":\"t1\",\"thread_name\":\"b\"}\n",
        )
        .unwrap();
        assert_eq!(codex_thread_names(&dir)["t1"], "b");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn reads_zstd_rollout() {
        // `zstd` 명령으로 압축한 두 줄짜리 기록. 명령이 없으면 건너뛴다.
        let dir = temp("zst");
        let text = "{\"a\":1}\n{\"b\":2}\n";
        let raw = dir.join("rollout.jsonl");
        fs::write(&raw, text).unwrap();
        let ok = std::process::Command::new("zstd")
            .args(["-q", "-f"])
            .arg(&raw)
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            let zst = dir.join("rollout.jsonl.zst");
            let values: Vec<Value> = json_lines(&zst).collect();
            assert_eq!(values.len(), 2);
            let mut found = Vec::new();
            collect_jsonl(&dir, &mut found);
            assert!(found.contains(&zst));
        }
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn recognizes_agent_processes() {
        assert!(agent_of_word("claude") == Some(Agent::Claude));
        assert!(agent_of_word("/opt/homebrew/bin/codex") == Some(Agent::Codex));
        // 네이티브 Claude Code는 프로세스 이름이 버전이다.
        assert!(
            agent_of_word("/Users/me/.local/share/claude/versions/2.1.332") == Some(Agent::Claude)
        );
        assert!(agent_of_word("2.1.332").is_none());
        assert!(agent_of_word("-zsh").is_none());
    }

    #[test]
    fn finds_codex_rollout_of_process_tree() {
        let pairs = [(10, 1), (11, 10), (12, 11), (20, 1)];
        assert_eq!(descendants(10, &pairs), vec![10, 11, 12]);
        let files = parse_lsof(
            "p11\nfcwd\nn/w\nf3\nn/h/.codex/sessions/2026/11/28/rollout-a.jsonl\nf4\nnlocalhost:1->x\n",
        );
        assert_eq!(
            files,
            vec![
                PathBuf::from("/w"),
                PathBuf::from("/h/.codex/sessions/2026/11/28/rollout-a.jsonl")
            ]
        );
        assert!(is_rollout(&files[1]));
        assert!(!is_rollout(Path::new("/h/.codex/sessions/x.jsonl.zst")));
    }

    // Open files of a process come from /proc or lsof, which Windows does not have.
    #[cfg(unix)]
    #[test]
    fn finds_rollout_held_open_by_child_process() {
        // 감싼 셸 아래 프로세스가 기록을 열어 둔다. 다른 기록은 열려 있지 않다.
        let dir = dunce::canonicalize(temp("pid")).unwrap();
        let held = dir.join("rollout-held.jsonl");
        fs::write(dir.join("rollout-other.jsonl"), "").unwrap();
        // `wait` closes the input, so `cat` ends too; killing the shell alone would leave its child.
        let mut child = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("exec 3>>'{}' 4<&0; cat <&4 & wait", held.display()))
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut found = None;
        for _ in 0..50 {
            found = pid_rollout(child.id(), &dir);
            if found.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(found, Some(held));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn skips_system_prompts() {
        assert_eq!(prompt_title("<command-name>x</command-name>"), None);
        assert_eq!(
            prompt_title("  블록 검색 고쳐줘\n둘째 줄"),
            Some("블록 검색 고쳐줘".into())
        );
    }

    /// 실제 기록으로 목록·짝짓기가 되는지 본다. 제목 같은 내용은 찍지 않고 개수와 걸린 시간만 찍는다.
    #[test]
    fn restored_tabs_do_not_share_a_session() {
        let id = |s: &str| Some(s.to_owned());
        // Two tabs guess the folder's latest session: only the first gets it.
        assert_eq!(
            assign_resume(vec![(false, id("a")), (false, id("a"))]),
            [id("a"), None]
        );
        // A tab's own session wins over another tab's guess, whatever the order.
        assert_eq!(
            assign_resume(vec![
                (false, id("a")),
                (true, id("a")),
                (true, id("b")),
                (true, None)
            ]),
            [None, id("a"), id("b"), None]
        );
    }

    /// 폴더는 `COZZLE_SCAN_ROOT`(없으면 지금 폴더). `cargo test -- --ignored --nocapture real_sessions`.
    #[test]
    #[ignore]
    fn real_sessions() {
        let root = std::env::var_os("COZZLE_SCAN_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap());
        let started = std::time::Instant::now();
        let list = load(std::slice::from_ref(&root));
        let claude = list.iter().filter(|s| s.agent == "claude").count();
        println!(
            "세션 {}개(Claude {claude}) {:?}",
            list.len(),
            started.elapsed()
        );
        assert!(
            list.iter()
                .all(|s| s.agent == "codex" || is_uuid(&s.id))
        );
        // 살아 있는 Claude Code 프로세스의 세션 정보로 복원 번호를 고르는지.
        let sessions = claude_dir(&home_dir().unwrap()).join("sessions");
        for entry in fs::read_dir(sessions).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(pid) = name.strip_suffix(".json").and_then(|p| p.parse().ok()) else {
                continue;
            };
            let info = claude_pid_info(pid).unwrap();
            let cwd = PathBuf::from(info["cwd"].as_str().unwrap_or_default());
            let id = resume_id(Agent::Claude, Some(pid), &cwd);
            let expected = claude_pid_session(&info, &cwd)
                .filter(|p| p.is_file())
                .map(|_| info["sessionId"].as_str().unwrap().to_owned());
            assert_eq!(id, expected);
            println!(
                "pid {pid}: {} {}",
                info["kind"].as_str().unwrap_or("?"),
                if id.is_some() {
                    "세션 일치"
                } else {
                    "기록 없음"
                }
            );
        }
    }
}

/// Finding session records from a live process and from a session info file, under a temporary home.
#[cfg(test)]
mod pid_tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn codex_session_is_the_rollout_its_process_holds_open() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::codex_session_is_the_rollout_its_process_holds_open"
        )) else {
            return;
        };
        let day = home.join(".codex/sessions/2026/12/08");
        fs::create_dir_all(&day).expect("temp home is writable");
        let rollout = day.join("rollout-2026-12-08-a.jsonl");
        fs::write(&rollout, "{}\n").expect("temp home is writable");
        fs::write(day.join("notes.txt"), "").expect("temp home is writable");
        // A process of ours standing in for Codex, with the record open as its input.
        let mut codex = std::process::Command::new("sleep")
            .arg("30")
            .stdin(fs::File::open(&rollout).expect("just written"))
            .spawn()
            .expect("sleep runs");
        let pid = codex.id();
        let found = codex_pid_session(pid);
        let _ = codex.kill();
        let _ = codex.wait();
        assert_eq!(found, Some(dunce::canonicalize(&rollout).expect("exists")));
        // Asked again within a moment, the answer comes from the short cache.
        assert_eq!(codex_pid_session(pid), found);
        // A process without a record has none.
        assert_eq!(codex_pid_session(std::process::id()), None);
    }

    #[test]
    fn claude_session_file_is_found_even_under_a_renamed_project_folder() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::claude_session_file_is_found_even_under_a_renamed_project_folder"
        )) else {
            return;
        };
        let id = "0b5c3a7e-1111-4222-8333-944455556666";
        let info = serde_json::json!({"sessionId": id, "cwd": "/work/app"});
        let expected = claude_project_dir(&home.join(".claude"), Path::new("/work/app")).join(format!("{id}.jsonl"));
        // Nowhere yet: the computed place.
        assert_eq!(claude_pid_session(&info, Path::new("/elsewhere")), Some(expected.clone()));
        let moved = home.join(".claude/projects/renamed");
        fs::create_dir_all(&moved).expect("temp home is writable");
        fs::write(moved.join(format!("{id}.jsonl")), "").expect("temp home is writable");
        assert_eq!(claude_pid_session(&info, Path::new("/elsewhere")), Some(moved.join(format!("{id}.jsonl"))));
        fs::create_dir_all(expected.parent().expect("a folder")).expect("writable");
        fs::write(&expected, "").expect("writable");
        assert_eq!(claude_pid_session(&info, Path::new("/elsewhere")), Some(expected));
        // An id that could leave the folder is refused.
        assert_eq!(claude_pid_session(&serde_json::json!({"sessionId": "../x"}), Path::new("/")), None);
    }
}

#[cfg(test)]
mod prop_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Session record times are agent-written text.
        #[test]
        fn record_times_never_panic(text in "[0-9\\-T:.Z가+ ]{0,30}") {
            parse_time(&text);
        }

        #[test]
        fn record_times_order_like_the_text(a in 0u64..4_000_000_000, b in 0u64..4_000_000_000) {
            let iso = |s: u64| {
                let t = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s);
                let days = s / 86_400;
                // Civil date from days (the inverse of parse_time's formula).
                let z = days as i64 + 719_468;
                let era = z.div_euclid(146_097);
                let doe = z - era * 146_097;
                let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
                let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
                let mp = (5 * doy + 2) / 153;
                let d = doy - (153 * mp + 2) / 5 + 1;
                let m = if mp < 10 { mp + 3 } else { mp - 9 };
                let y = yoe + era * 400 + i64::from(m <= 2);
                let r = s % 86_400;
                (t, format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.5Z", r / 3600, r / 60 % 60, r % 60))
            };
            for s in [a, b] {
                let (t, text) = iso(s);
                prop_assert_eq!(parse_time(&text), Some(t + std::time::Duration::from_millis(500)), "{}", text);
            }
        }
    }
}

#[cfg(test)]
mod record_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ages_read_like_a_clock() {
        let ago = |secs| time_ago(SystemTime::now() - Duration::from_secs(secs));
        assert_eq!(ago(5), tr("sessions.ago.now"));
        assert_eq!(ago(125), tr_args("sessions.ago.mins", &[("n", &2)]));
        assert_eq!(ago(3 * 3_600 + 10), tr_args("sessions.ago.hours", &[("n", &3)]));
        assert_eq!(ago(86_400 + 10), tr("sessions.ago.yesterday"));
        assert_eq!(ago(5 * 86_400 + 10), tr_args("sessions.ago.days", &[("n", &5)]));
        // A time in the future (a clock moved back) reads as now.
        assert_eq!(time_ago(SystemTime::now() + Duration::from_secs(600)), tr("sessions.ago.now"));
    }

    #[test]
    fn the_last_started_process_owns_a_shared_session() {
        let at = |s| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        let claims = vec![(10, at(100), "s".to_owned()), (11, at(200), "s".to_owned()), (12, at(300), "t".to_owned())];
        assert!(!newest_claim(10, "s", &claims));
        assert!(newest_claim(11, "s", &claims));
        // A newer process on another session does not count.
        assert!(newest_claim(11, "s", &claims[..2]));
        // A pid without a claim cannot be judged and keeps its session.
        assert!(newest_claim(99, "s", &claims));
        // Same start time: the higher pid wins, so exactly one owns it.
        let tie = vec![(20, at(5), "s".to_owned()), (21, at(5), "s".to_owned())];
        assert!(!newest_claim(20, "s", &tie) && newest_claim(21, "s", &tie));
    }

    #[cfg(unix)]
    #[test]
    fn quoted_text_is_one_shell_word() {
        for text in ["plain", "it's", "a b; rm -rf ~ $(x) `y` \"z\"", ""] {
            let out = std::process::Command::new("/bin/sh")
                .args(["-c", &format!("printf %s {}", shell_quote(text))])
                .output()
                .unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout), text);
        }
    }

    #[test]
    fn codex_counts_conversation_messages_only() {
        let message = |role: &str, text: &str| {
            json!({"type": "response_item", "payload": {"type": "message", "role": role, "content": [{"text": text}]}})
        };
        let lines = vec![
            message("user", "<environment_context>cwd</environment_context>"),
            message("developer", "rules"),
            message("user", "Fix the leap year bug\nin date.rs"),
            json!({"type": "response_item", "payload": {"type": "function_call"}}),
            message("assistant", "Done."),
            message("user", "Thanks"),
            json!({"type": "response_item", "payload": {"type": "message", "role": "user", "content": []}}),
        ];
        let (title, count) = codex_messages(lines.into_iter());
        assert_eq!(title.as_deref(), Some("Fix the leap year bug"));
        assert_eq!(count, 3);
        assert_eq!(codex_messages(std::iter::empty()), (None, 0));
    }

    #[test]
    fn user_title_beats_the_automatic_one_at_the_end_of_a_record() {
        let lines = [
            json!({"type": "user", "message": {"content": "first prompt"}}),
            json!({"type": "ai-title", "aiTitle": "Old automatic"}),
            json!({"type": "custom-title", "customTitle": "Named by me"}),
            json!({"type": "ai-title", "aiTitle": "New automatic"}),
        ];
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        let path = fixtures::write_temp("tail-title", "s.jsonl", &text);
        assert_eq!(claude_tail_title(&path).as_deref(), Some("Named by me"));
        // Without a custom title the newest automatic one wins.
        let text: String = [&lines[0], &lines[1], &lines[3]].iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(&path, text).unwrap();
        assert_eq!(claude_tail_title(&path).as_deref(), Some("New automatic"));
        assert_eq!(claude_tail_title(&path.with_extension("gone")), None);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn head_reads_a_bounded_number_of_lines() {
        let text: String = (0..HEAD_LINES + 10).map(|i| format!("{{\"n\":{i}}}\nnot json\n")).collect();
        let path = fixtures::write_temp("head", "s.jsonl", &text);
        let head = head_lines(&path);
        // Every other line is not JSON and is skipped, but still counts toward the cap.
        assert_eq!(head.len(), HEAD_LINES / 2);
        assert_eq!(head[0]["n"], 0);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn names_and_ids() {
        assert_eq!(Agent::Claude.label(), "Claude Code");
        assert_eq!(Agent::Codex.label(), "Codex");
        assert_eq!(workspace_name(Path::new("/w/example-app")), "example-app");
        assert_eq!(workspace_name(Path::new("/")), "");
        assert!(is_uuid("0d6c1f2e-aa11-4b22-8c33-0123456789ab"));
        assert!(!is_uuid("0d6c1f2e_aa11-4b22-8c33-0123456789ab"));
        assert!(!is_uuid("0d6c1f2e-aa11-4b22-8c33-0123456789a"));
    }

    const CLAUDE_ID: &str = "5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5";
    const CODEX_ID: &str = "019a0b1c-2d3e-7f40-8152-6374a5b6c7d8";

    /// A home with one Claude Code and one Codex session in `/work/example-app`, as the CLIs leave them.
    fn agent_home(home: &Path) {
        let copy = |rel: &str, to: PathBuf| {
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::copy(fixtures::path(rel), to).unwrap();
        };
        let claude = home.join(".claude");
        copy(
            "claude-code/session.jsonl",
            claude.join(format!("projects/-work-example-app/{CLAUDE_ID}.jsonl")),
        );
        copy("claude-code/session-pid.json", claude.join("sessions/41001.json"));
        copy(
            "codex/rollout-2026-11-30T09-00-00-019a0b1c-2d3e-7f40-8152-6374a5b6c7d8.jsonl",
            home.join(".codex/sessions/2026/11/30/rollout-2026-11-30T09-00-00-019a0b1c-2d3e-7f40-8152-6374a5b6c7d8.jsonl"),
        );
        copy("codex/session_index.jsonl", home.join(".codex/session_index.jsonl"));
    }

    #[test]
    fn lists_both_agents_sessions_of_a_folder_from_home() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::lists_both_agents_sessions_of_a_folder_from_home"
        )) else {
            return;
        };
        let root = PathBuf::from("/work/example-app");
        assert!(load(std::slice::from_ref(&root)).is_empty());
        agent_home(&home);
        // A `claude -p` record in the same folder is not a session to list or resume.
        let sdk = home.join(".claude/projects/-work-example-app/0d6c1f2e-aa11-4b22-8c33-0123456789ab.jsonl");
        fs::write(&sdk, r#"{"type":"user","entrypoint":"sdk-cli","message":{"content":"batch job"}}"#).unwrap();
        let sessions = load(std::slice::from_ref(&root));
        let mut found: Vec<(&str, &str, &str)> = sessions
            .iter()
            .map(|s| (s.agent, s.id.as_str(), s.workspace.as_str()))
            .collect();
        found.sort_by_key(|f| f.1.to_owned());
        assert_eq!(
            found,
            [
                ("codex", CODEX_ID, "example-app"),
                ("claude", CLAUDE_ID, "example-app"),
            ]
        );
        let codex = sessions.iter().find(|s| s.agent == "codex").unwrap();
        assert_eq!(codex.title, "Leap year fix");
        let claude = sessions.iter().find(|s| s.agent == "claude").unwrap();
        assert_eq!(claude.branch.as_deref(), Some("feature/date-fix"));
        assert_eq!(claude_session_starts(&root).len(), 1);
        // Another folder has none.
        assert!(load(&[PathBuf::from("/work/other")]).is_empty());
    }

    #[test]
    fn latest_session_of_a_folder_is_resumed() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::latest_session_of_a_folder_is_resumed"
        )) else {
            return;
        };
        let root = Path::new("/work/example-app");
        assert_eq!(latest_id(Agent::Claude, root), None);
        agent_home(&home);
        assert_eq!(latest_id(Agent::Claude, root).as_deref(), Some(CLAUDE_ID));
        assert_eq!(latest_id(Agent::Codex, root).as_deref(), Some(CODEX_ID));
        assert_eq!(latest_id(Agent::Codex, Path::new("/work/other")), None);
        assert_eq!(resume_id(Agent::Codex, None, root).as_deref(), Some(CODEX_ID));
    }

    #[test]
    fn tab_process_session_comes_first_and_is_given_out_once() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::tab_process_session_comes_first_and_is_given_out_once"
        )) else {
            return;
        };
        agent_home(&home);
        let root = Path::new("/work/example-app");
        let info = claude_pid_info(41001).expect("the pid file was written");
        assert_eq!(
            claude_pid_session(&info, root),
            Some(home.join(format!(".claude/projects/-work-example-app/{CLAUDE_ID}.jsonl")))
        );
        assert_eq!(claude_pid_info(41002), None);
        let yes = |_: u32, _: &str| true;
        let tabs = [
            (Agent::Claude, None, root),
            (Agent::Claude, Some(41001), root),
            (Agent::Codex, None, root),
        ];
        // The tab whose process reports the session gets it, the folder guess does not repeat it.
        assert_eq!(
            resume_ids(&tabs, &yes),
            [None, Some(CLAUDE_ID.to_owned()), Some(CODEX_ID.to_owned())]
        );
        // A process that does not own its reported session resumes nothing.
        let no = |_: u32, _: &str| false;
        assert_eq!(resume_ids(&tabs[1..2], &no), [None]);
    }

    #[test]
    fn newer_process_on_the_same_session_supersedes_the_older() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::newer_process_on_the_same_session_supersedes_the_older"
        )) else {
            return;
        };
        agent_home(&home);
        let sessions = home.join(".claude/sessions");
        let mut newer: Value = serde_json::from_str(&fs::read_to_string(sessions.join("41001.json")).unwrap()).unwrap();
        newer["pid"] = 41002.into();
        newer["startedAt"] = 1_796_000_100_000u64.into();
        fs::write(sessions.join("41002.json"), newer.to_string()).unwrap();
        let alive = |_| true;
        assert!(superseded(CLAUDE_ID, &[41001], alive));
        assert!(!superseded(CLAUDE_ID, &[41002], alive));
        // The newer one has ended: the older owns its session again.
        assert!(!superseded(CLAUDE_ID, &[41001], |pid| pid != 41002));
    }
}
