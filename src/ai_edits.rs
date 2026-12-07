//! 파일 패널 아래 "AI 편집 중" 목록. 탭에서 도는 에이전트가 방금 고친 파일.
//!
//! 사용자가 직접 고친 파일이 섞이지 않게 파일 감시 대신 에이전트의 세션 기록을 읽는다.
//! - Claude Code: `tool_use`의 `Edit`·`MultiEdit`·`Write`·`NotebookEdit`(`file_path`·`notebook_path`).
//!   서브에이전트 기록(`<세션>/subagents/**/agent-*.jsonl`)도 본다.
//! - Codex: `event_msg`의 `changes`(경로 → 바뀜). 지금 판은 `item_completed`의 `item.changes`(`FileChange`),
//!   옛 판은 `patch_apply_begin`·`patch_apply_end`의 `changes`. 옮긴 파일은 `move_path`.
//!
//! - 셸 명령(Claude `Bash`, Codex `exec_command` 등)으로 고친 파일은 기록에 경로가 없다. 명령이 시작된 때
//!   (`timestamp`)부터 결과가 붙은 때까지 워크스페이스에서 수정 시각이 바뀐 파일을 그 명령의 편집으로 센다.
//!
//! - cozzle이 붙인 Claude Code 훅(`cozzle-cli agent-hook`)이 남기는 `<세션>.edits`도 읽는다. 세션 기록을 남기지 않는
//!   세션, 기록이 늦게 생기는 서브에이전트, 기록 찾기가 빗나간 탭도 이것으로 잡는다. 탭은 훅 상태 파일의 `pids`로 잇는다.
//!
//! 기록은 지난번에 읽은 자리부터 새로 붙은 바이트만 읽는다. 끝나지 않은 줄은 다음에 읽는다.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

use crate::agent_state::{self, HookEdit};
use crate::sessions::{self, parse_time, Agent};

/// 마지막 편집 뒤 목록에 남는 시간.
pub const TTL: Duration = Duration::from_secs(5);
/// 이만큼 읽지 않은 기록은 다시 볼 때 끝으로 건너뛴다. 그새 쓴 것은 이미 지난 편집이다.
const SKIP_AFTER: Duration = TTL;
/// Codex 기록을 다시 찾는 간격. 찾을 때 세션 폴더를 훑어서 매번 하지 않는다.
const CODEX_LOOKUP: Duration = Duration::from_secs(2);

/// 에이전트가 도는 터미널 하나.
#[derive(Clone)]
pub struct Target {
    pub agent: Agent,
    /// 그 탭의 워크스페이스. 이 안의 파일만 받는다.
    pub root: PathBuf,
    pub cwd: PathBuf,
    pub pid: Option<u32>,
    /// The terminal tab, so a diff comment can go back to the agent that made the change.
    pub tab: usize,
}

/// 기록에서 찾은 편집 한 건. `path`는 정리한 절대 경로다.
#[derive(Clone, PartialEq, Debug)]
pub struct Found {
    pub agent: Agent,
    pub root: PathBuf,
    pub path: PathBuf,
    pub tab: usize,
}

/// 기록 파일마다 읽은 자리.
#[derive(Default)]
pub struct Tails {
    offsets: HashMap<PathBuf, (u64, Instant)>,
    /// (프로세스 번호, 작업 폴더) → (찾은 때, 그 Codex가 쓰는 기록).
    codex: HashMap<(Option<u32>, PathBuf), (Instant, Option<PathBuf>)>,
    started: Option<SystemTime>,
    /// 결과를 기다리는 셸 명령: 호출 id → 시작한 때.
    shells: HashMap<String, SystemTime>,
    /// Per hook edit record: (offset read, latest time seen in ms, file id from `file_id`).
    hooks: HashMap<PathBuf, (u64, u64, u64)>,
    /// 지난번에 읽은 (프로세스 번호, 기록 파일, 읽은 자리). 화면 상태 덤프가 쓴다.
    pub watched: Vec<(Option<u32>, PathBuf, u64)>,
}

impl Tails {
    /// 터미널마다 기록의 새 줄을 읽어 편집을 찾는다. 같은 파일은 한 번만 낸다.
    pub fn poll(&mut self, targets: &[Target]) -> Vec<Found> {
        let started = *self.started.get_or_insert_with(SystemTime::now);
        let now = Instant::now();
        let now_ms = unix_ms(SystemTime::now());
        let hook_dir = sessions::statusline_dir();
        let mut found: Vec<Found> = Vec::new();
        self.watched.clear();
        for target in targets {
            let hook_files = match (target.agent, target.pid, &hook_dir) {
                (Agent::Claude, Some(pid), Some(dir)) => agent_state::edit_files(dir, pid),
                _ => Vec::new(),
            };
            // 훅이 셸 명령을 알려 주면 기록으로 같은 명령을 또 훑지 않는다.
            let hooked = !hook_files.is_empty();
            let mut paths = Vec::new();
            for file in hook_files {
                paths.extend(self.read_hook(&file, &target.root, now_ms));
                let offset = self.hooks.get(&file).map_or(0, |(o, ..)| *o);
                self.watched.push((target.pid, file, offset));
            }
            for file in self.files(target, now) {
                let lines = self.read_new(&file, started, now);
                let offset = self.offsets.get(&file).map_or(0, |(o, _)| *o);
                self.watched.push((target.pid, file.clone(), offset));
                for line in lines {
                    paths.extend(match target.agent {
                        Agent::Claude => claude_paths(&line, &target.cwd),
                        Agent::Codex => codex_paths(&line, &target.cwd),
                    });
                    for shell in shell_events(&line, target.agent) {
                        match shell {
                            Shell::Start(id, at) => {
                                self.shells.insert(id, at);
                            }
                            Shell::End(id) => {
                                if let Some(at) = self.shells.remove(&id)
                                    && !hooked
                                {
                                    // 기록 시각과 파일 시각의 어긋남을 조금 봐준다.
                                    let since =
                                        at.checked_sub(Duration::from_secs(1)).unwrap_or(at);
                                    paths.extend(changed_since(&target.root, since));
                                }
                            }
                        }
                    }
                }
            }
            add_unique(&mut found, target.agent, &target.root, target.tab, paths);
        }
        found
    }

    /// 훅 편집 기록의 새 줄에서 고친 파일. 지난 `TTL` 안의 줄만 받는다.
    fn read_hook(&mut self, path: &Path, root: &Path, now_ms: u64) -> Vec<PathBuf> {
        let Ok(meta) = std::fs::metadata(path) else {
            return Vec::new();
        };
        let (len, file) = (meta.len(), file_id(path, &meta));
        let (offset, last, seen) = self.hooks.get(path).copied().unwrap_or((0, 0, file));
        // Rotated (rewritten with only its tail, as a new file): read from the start but skip lines
        // already seen. The new file can be longer than the old offset, so the file id tells.
        let shrunk = len < offset || file != seen;
        let from = if shrunk { 0 } else { offset };
        let (lines, consumed) = read_lines(path, from, len);
        let fresh = now_ms.saturating_sub(TTL.as_millis() as u64);
        let mut newest = last;
        let mut paths = Vec::new();
        for edit in lines.iter().filter_map(|l| agent_state::parse_edit(l)) {
            let at = match edit {
                HookEdit::Files(at, _) | HookEdit::Shell(_, at, _) => at,
            };
            newest = newest.max(at);
            if at < fresh || (shrunk && at <= last) {
                continue;
            }
            match edit {
                HookEdit::Files(_, files) => paths.extend(files),
                HookEdit::Shell(start, _, cwd) => {
                    // 기록 시각과 파일 시각의 어긋남을 조금 봐준다.
                    let since =
                        SystemTime::UNIX_EPOCH + Duration::from_millis(start.saturating_sub(1000));
                    paths.extend(changed_since(&shell_root(cwd.as_deref(), root), since));
                }
            }
        }
        self.hooks
            .insert(path.to_path_buf(), (from + consumed, newest, file));
        paths
    }

    fn files(&mut self, target: &Target, now: Instant) -> Vec<PathBuf> {
        match target.agent {
            Agent::Claude => {
                // Only the session this process owns: the folder's latest record may be another tab's.
                let session = target
                    .pid
                    .and_then(|pid| crate::subagents::session_file(pid, &target.cwd));
                let Some(session) = session else {
                    return Vec::new();
                };
                let mut files = Vec::new();
                crate::subagents::collect(
                    &session.with_extension("").join("subagents"),
                    &mut files,
                );
                files.insert(0, session);
                files
            }
            Agent::Codex => {
                let key = (target.pid, target.cwd.clone());
                let cached = self
                    .codex
                    .get(&key)
                    .filter(|(at, _)| now.duration_since(*at) < CODEX_LOOKUP);
                let file = match cached {
                    Some((_, file)) => file.clone(),
                    None => {
                        // 같은 폴더에 Codex가 여럿이어도 탭마다 제 기록을 따라가게 프로세스가 연 파일을 먼저 본다.
                        let file = target
                            .pid
                            .and_then(sessions::codex_pid_session)
                            .or_else(|| sessions::latest_file(Agent::Codex, &target.cwd))
                            .filter(|p| p.extension().is_some_and(|e| e == "jsonl"));
                        self.codex.insert(key, (now, file.clone()));
                        file
                    }
                };
                file.into_iter().collect()
            }
        }
    }

    /// 처음 보는 기록은 끝에서 시작한다. 지켜보기 시작한 뒤 생긴 기록(새 세션·서브에이전트)만 처음부터 읽는다.
    fn read_new(&mut self, path: &Path, started: SystemTime, now: Instant) -> Vec<String> {
        let Ok(meta) = std::fs::metadata(path) else {
            return Vec::new();
        };
        let len = meta.len();
        let offset = match self.offsets.get(path) {
            Some((offset, seen)) if now.duration_since(*seen) <= SKIP_AFTER && *offset <= len => {
                *offset
            }
            Some(_) => len,
            None if meta.created().is_ok_and(|c| c > started) => 0,
            None => len,
        };
        let (lines, consumed) = read_lines(path, offset, len);
        self.offsets
            .insert(path.to_path_buf(), (offset + consumed, now));
        lines
    }
}

/// `offset`부터 `len`까지 읽어 끝난 줄만 돌려준다. 몇 바이트를 썼는지도 함께.
/// Identity of the file behind a path: a rotation writes a new file and renames it over the old one.
fn file_id(path: &Path, meta: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    {
        let _ = path;
        std::os::unix::fs::MetadataExt::ino(meta)
    }
    // NTFS gives a file renamed over a just-replaced name the old file's creation time, so the
    // creation time cannot tell a rotation. The file index can.
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle as _;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let _ = meta;
        let Ok(file) = File::open(path) else {
            return 0;
        };
        // SAFETY: an all-zero struct is valid, and the handle is open for the call.
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return 0;
        }
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow)
    }
}

fn read_lines(path: &Path, offset: u64, len: u64) -> (Vec<String>, u64) {
    if len <= offset {
        return (Vec::new(), 0);
    }
    let Ok(mut file) = File::open(path) else {
        return (Vec::new(), 0);
    };
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(offset)).is_err()
        || file.take(len - offset).read_to_end(&mut bytes).is_err()
    {
        return (Vec::new(), 0);
    }
    let Some(end) = bytes.iter().rposition(|&b| b == b'\n') else {
        return (Vec::new(), 0);
    };
    let lines = String::from_utf8_lossy(&bytes[..end])
        .lines()
        .map(str::to_owned)
        .collect();
    (lines, end as u64 + 1)
}

const CLAUDE_EDIT_TOOLS: [&str; 4] = ["Edit", "MultiEdit", "Write", "NotebookEdit"];

/// Claude Code 기록 한 줄에서 편집 도구가 고친 파일. 상대 경로는 그 줄의 `cwd`(없으면 `cwd`) 기준.
pub fn claude_paths(line: &str, cwd: &Path) -> Vec<PathBuf> {
    // 도구 결과 한 줄이 수 MB일 때가 있어 먼저 걸러 낸다.
    if !line.contains("\"tool_use\"") {
        return Vec::new();
    }
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    if value["type"] != "assistant" {
        return Vec::new();
    }
    let base = value["cwd"].as_str().map_or(cwd, Path::new);
    value["message"]["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| {
            item["type"] == "tool_use"
                && item["name"]
                    .as_str()
                    .is_some_and(|n| CLAUDE_EDIT_TOOLS.contains(&n))
        })
        .filter_map(|item| {
            let input = &item["input"];
            input["file_path"]
                .as_str()
                .or_else(|| input["notebook_path"].as_str())
        })
        .map(|p| base.join(p))
        .collect()
}

/// Codex 기록 한 줄에서 바뀐 파일.
pub fn codex_paths(line: &str, cwd: &Path) -> Vec<PathBuf> {
    if !line.contains("\"changes\"") {
        return Vec::new();
    }
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    if value["type"] != "event_msg" {
        return Vec::new();
    }
    let payload = &value["payload"];
    let changes = match payload["type"].as_str() {
        Some("item_completed") if payload["item"]["type"] == "FileChange" => {
            &payload["item"]["changes"]
        }
        Some("patch_apply_begin" | "patch_apply_end") => &payload["changes"],
        _ => return Vec::new(),
    };
    let Some(changes) = changes.as_object() else {
        return Vec::new();
    };
    changes
        .iter()
        .flat_map(|(path, change)| {
            std::iter::once(path.as_str()).chain(change["move_path"].as_str())
        })
        .map(|p| cwd.join(p))
        .collect()
}

/// 셸 명령의 시작과 끝.
#[derive(Debug, PartialEq)]
pub enum Shell {
    Start(String, SystemTime),
    End(String),
}

const CODEX_SHELLS: [&str; 4] = ["exec_command", "shell", "shell_command", "local_shell"];

/// 기록 한 줄의 셸 명령 시작·끝.
pub fn shell_events(line: &str, agent: Agent) -> Vec<Shell> {
    let hint = match agent {
        Agent::Claude => "tool_",
        Agent::Codex => "call",
    };
    if !line.contains(hint) {
        return Vec::new();
    }
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    let at = value["timestamp"].as_str().and_then(parse_time);
    let start = |id: &Value| Some(Shell::Start(id.as_str()?.to_owned(), at?));
    let end = |id: &Value| Some(Shell::End(id.as_str()?.to_owned()));
    match agent {
        Agent::Claude => value["message"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| match item["type"].as_str()? {
                "tool_use" if item["name"] == "Bash" => start(&item["id"]),
                "tool_result" => end(&item["tool_use_id"]),
                _ => None,
            })
            .collect(),
        Agent::Codex => {
            let payload = &value["payload"];
            if value["type"] != "response_item" {
                return Vec::new();
            }
            match payload["type"].as_str() {
                Some("function_call" | "local_shell_call")
                    if payload["type"] == "local_shell_call"
                        || payload["name"]
                            .as_str()
                            .is_some_and(|n| CODEX_SHELLS.contains(&n)) =>
                {
                    start(&payload["call_id"]).into_iter().collect()
                }
                Some("function_call_output") => end(&payload["call_id"]).into_iter().collect(),
                _ => Vec::new(),
            }
        }
    }
}

/// 워크스페이스 안의 파일만, 이미 있는 파일은 빼고 더한다. 훅과 세션 기록이 같은 편집을 함께 알린다.
fn add_unique(found: &mut Vec<Found>, agent: Agent, root: &Path, tab: usize, paths: Vec<PathBuf>) {
    for path in paths {
        let Some(path) = inside(&path, root) else {
            continue;
        };
        if !found.iter().any(|f| f.path == path && f.root == root) {
            found.push(Found {
                agent,
                path,
                root: root.to_path_buf(),
                tab,
            });
        }
    }
}

fn unix_ms(at: SystemTime) -> u64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// 셸 명령이 고친 파일을 찾을 폴더. 작업 폴더가 워크스페이스 안이면 그 폴더를 품은 Git 작업 트리
/// (워크스페이스 아래 워크트리일 수 있다), 아니면 워크스페이스 전체.
/// 워크트리가 여럿이면 워크스페이스 전체를 훑다 상한에 걸려 정작 고친 곳에 닿지 못한다.
fn shell_root(cwd: Option<&Path>, root: &Path) -> PathBuf {
    let Some(cwd) = cwd.and_then(|c| inside(c, root)) else {
        return root.to_path_buf();
    };
    let real = resolve(root);
    cwd.ancestors()
        .take_while(|dir| *dir != real)
        .find(|dir| dir.join(".git").exists())
        .map_or_else(|| root.to_path_buf(), Path::to_path_buf)
}

/// 셸 명령이 고친 파일을 찾을 때 들어가지 않는 폴더.
const SKIP_DIRS: [&str; 8] = [
    ".git",
    "node_modules",
    "target",
    ".next",
    "dist",
    "build",
    ".turbo",
    ".pnpm-store",
];
/// 한 번에 살펴보는 항목 수 상한. 큰 워크스페이스에서 멈추지 않게 한다.
const WALK_LIMIT: usize = 50_000;

/// `root` 아래에서 `since` 뒤에 수정 시각이 바뀐 파일.
// ponytail: 명령마다 나무를 훑는다. 느리면 파일 시스템 알림으로 바꾼다.
pub fn changed_since(root: &Path, since: SystemTime) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    let mut seen = 0;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > WALK_LIMIT {
                return found;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                let name = entry.file_name();
                if !SKIP_DIRS.iter().any(|s| name == *s) {
                    stack.push(entry.path());
                }
            } else if kind.is_file()
                && entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t >= since)
            {
                found.push(entry.path());
            }
        }
    }
    found
}

/// `root` 안에 있으면 정리한 절대 경로. `..`을 풀고 심볼릭 링크를 따라간다.
/// 지워진 파일은 있는 부모까지 따라간 뒤 남은 이름을 붙인다.
pub fn inside(path: &Path, root: &Path) -> Option<PathBuf> {
    let root = resolve(root);
    let path = resolve(path);
    (path != root && path.starts_with(&root)).then_some(path)
}

fn resolve(path: &Path) -> PathBuf {
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                clean.pop();
            }
            Component::CurDir => {}
            other => clean.push(other),
        }
    }
    let mut rest = Vec::new();
    let mut base = clean.as_path();
    loop {
        if let Ok(real) = dunce::canonicalize(base) {
            return rest.iter().rev().fold(real, |p, name| p.join(name));
        }
        match (base.parent(), base.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                base = parent;
            }
            _ => return clean,
        }
    }
}

/// 목록의 한 줄.
#[derive(Clone, Debug)]
pub struct Edit {
    pub agent: Agent,
    pub root: PathBuf,
    pub path: PathBuf,
    pub at: Instant,
    /// 시간이 다 돼 흐려지는 중. 다음 갱신에서 빠진다.
    pub leaving: bool,
}

/// 새로 고친 것이 앞.
#[derive(Default)]
pub struct Edits {
    pub list: Vec<Edit>,
}

impl Edits {
    /// 편집 한 건. 같은 파일이면 시간을 새로 재고 맨 앞으로 옮긴다.
    pub fn record(&mut self, found: Found, now: Instant) {
        self.list
            .retain(|e| !(e.path == found.path && e.root == found.root));
        self.list.insert(
            0,
            Edit {
                agent: found.agent,
                root: found.root,
                path: found.path,
                at: now,
                leaving: false,
            },
        );
    }

    /// 흐려지던 줄은 빼고, 시간이 다 된 줄은 흐려지게 한다. `fade`가 거짓이면(동작 줄이기) 바로 뺀다.
    /// 바뀐 게 있으면 참.
    pub fn expire(&mut self, now: Instant, fade: bool) -> bool {
        let before = self.list.len();
        self.list.retain(|e| !e.leaving);
        let mut changed = self.list.len() != before;
        for edit in &mut self.list {
            if now.duration_since(edit.at) >= TTL {
                edit.leaving = true;
                changed = true;
            }
        }
        if !fade {
            self.list.retain(|e| !e.leaving);
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::fixtures;
    use std::io::Write;

    /// Contract: edited files and shell runs from both transcripts, unchanged when a newer CLI adds
    /// fields and records.
    #[test]
    fn contract_edit_records() {
        let cwd = Path::new("/work/example-app");
        let codex = "codex/rollout-2026-11-30T09-00-00-019a0b1c-2d3e-7f40-8152-6374a5b6c7d8.jsonl";
        let at = |s: &str| parse_time(s).unwrap();
        for unknowns in [false, true] {
            let text = |rel: &str| {
                let text = fixtures::text(rel);
                if unknowns { fixtures::with_unknowns(&text) } else { text }
            };
            let claude = text("claude-code/session.jsonl");
            let paths: Vec<PathBuf> = claude.lines().flat_map(|l| claude_paths(l, cwd)).collect();
            assert_eq!(paths, vec![PathBuf::from("/work/example-app/src/date.rs")]);
            let shells: Vec<Shell> = claude
                .lines()
                .flat_map(|l| shell_events(l, Agent::Claude))
                .collect();
            // Every tool result is an end; the reader drops ends whose start it never saw.
            assert_eq!(
                shells,
                vec![
                    Shell::End("toolu_01ExampleEdit".into()),
                    Shell::Start("toolu_01ExampleBash".into(), at("2026-11-30T09:00:08.000Z")),
                    Shell::End("toolu_01ExampleBash".into()),
                ]
            );

            let codex = text(codex);
            let paths: Vec<PathBuf> = codex.lines().flat_map(|l| codex_paths(l, cwd)).collect();
            let date = PathBuf::from("/work/example-app/src/date.rs");
            assert_eq!(
                paths,
                vec![
                    date.clone(),
                    date,
                    cwd.join("src/date_util.rs"),
                    cwd.join("src/calendar.rs"),
                ]
            );
            let shells: Vec<Shell> = codex
                .lines()
                .flat_map(|l| shell_events(l, Agent::Codex))
                .collect();
            assert_eq!(
                shells,
                vec![
                    Shell::Start("call_ExampleA1".into(), at("2026-11-30T09:00:03.000Z")),
                    Shell::End("call_ExampleA1".into()),
                    Shell::Start("call_ExampleC3".into(), at("2026-11-30T09:00:12.000Z")),
                    Shell::End("call_ExampleC3".into()),
                ]
            );
        }
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cozzle-edits-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dunce::canonicalize(&dir).unwrap()
    }

    fn tool(name: &str, input: &str) -> String {
        format!(
            r#"{{"type":"assistant","cwd":"/w","isSidechain":false,"message":{{"content":[{{"type":"text","text":"x"}},{{"type":"tool_use","id":"t","name":"{name}","input":{input}}}]}}}}"#
        )
    }

    #[test]
    fn claude_edit_tools() {
        let cwd = Path::new("/elsewhere");
        let path = |line: String| claude_paths(&line, cwd);
        assert_eq!(
            path(tool(
                "Edit",
                r#"{"file_path":"/w/a.rs","old_string":"a","new_string":"b","replace_all":false}"#
            )),
            vec![PathBuf::from("/w/a.rs")]
        );
        assert_eq!(
            path(tool("MultiEdit", r#"{"file_path":"/w/b.rs","edits":[]}"#)),
            vec![PathBuf::from("/w/b.rs")]
        );
        assert_eq!(
            path(tool("Write", r#"{"file_path":"src/c.rs","content":"x"}"#)),
            vec![PathBuf::from("/w/src/c.rs")]
        );
        assert_eq!(
            path(tool(
                "NotebookEdit",
                r#"{"notebook_path":"/w/n.ipynb","new_source":"x"}"#
            )),
            vec![PathBuf::from("/w/n.ipynb")]
        );
        assert!(path(tool("Read", r#"{"file_path":"/w/a.rs"}"#)).is_empty());
        // 사용자 줄의 도구 결과는 편집이 아니다.
        assert!(claude_paths(r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"tool_use"}]}}"#, cwd).is_empty());
        assert!(claude_paths("{\"tool_use\" broken", cwd).is_empty());
    }

    #[test]
    fn shell_commands_and_files_they_touch() {
        let t = parse_time("2026-11-28T13:35:48.120Z").unwrap();
        assert_eq!(
            t.duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
            1_795_872_948_120
        );
        assert_eq!(
            parse_time("1970-01-01T00:00:01Z"),
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1))
        );
        assert_eq!(parse_time("nope"), None);
        let bash = r#"{"type":"assistant","timestamp":"1970-01-01T00:00:01Z","message":{"content":[{"type":"tool_use","id":"b1","name":"Bash","input":{"command":"sed -i x a"}},{"type":"tool_use","id":"r1","name":"Read","input":{}}]}}"#;
        assert_eq!(
            shell_events(bash, Agent::Claude),
            vec![Shell::Start(
                "b1".into(),
                SystemTime::UNIX_EPOCH + Duration::from_secs(1)
            )]
        );
        let result = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"b1","content":"ok"}]}}"#;
        assert_eq!(
            shell_events(result, Agent::Claude),
            vec![Shell::End("b1".into())]
        );
        let call = r#"{"timestamp":"1970-01-01T00:00:02Z","type":"response_item","payload":{"type":"function_call","name":"exec_command","arguments":"{}","call_id":"c1"}}"#;
        assert_eq!(
            shell_events(call, Agent::Codex),
            vec![Shell::Start(
                "c1".into(),
                SystemTime::UNIX_EPOCH + Duration::from_secs(2)
            )]
        );
        let other = r#"{"timestamp":"1970-01-01T00:00:02Z","type":"response_item","payload":{"type":"function_call","name":"find_symbol","call_id":"c2"}}"#;
        assert!(shell_events(other, Agent::Codex).is_empty());
        let out = r#"{"type":"response_item","payload":{"type":"function_call_output","call_id":"c1","output":"x"}}"#;
        assert_eq!(
            shell_events(out, Agent::Codex),
            vec![Shell::End("c1".into())]
        );

        // 명령 뒤에 바뀐 파일만, 건너뛰는 폴더는 빼고.
        let dir = temp("shell");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules/x")).unwrap();
        std::fs::write(dir.join("old.txt"), "x").unwrap();
        let since = SystemTime::now();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(dir.join("src/new.rs"), "x").unwrap();
        std::fs::write(dir.join("node_modules/x/i.js"), "x").unwrap();
        let old = std::fs::File::options()
            .write(true)
            .open(dir.join("old.txt"))
            .unwrap();
        old.set_modified(since - Duration::from_secs(60)).unwrap();
        assert_eq!(changed_since(&dir, since), vec![dir.join("src/new.rs")]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn codex_file_changes() {
        let cwd = Path::new("/w");
        let now = r#"{"timestamp":"2026-05-21T11:56:13.616Z","type":"event_msg","payload":{"type":"item_completed","thread_id":"t","turn_id":"u","item":{"type":"FileChange","id":"call_1","changes":{"/w/src/a.tsx":{"type":"update","unified_diff":"@@","move_path":"/w/src/b.tsx"},"notes.md":{"type":"add","content":"x"}},"status":"completed"}}}"#;
        let mut paths = codex_paths(now, cwd);
        paths.sort();
        assert_eq!(
            paths,
            vec![
                PathBuf::from("/w/notes.md"),
                PathBuf::from("/w/src/a.tsx"),
                PathBuf::from("/w/src/b.tsx")
            ]
        );
        let old = r#"{"type":"event_msg","payload":{"type":"patch_apply_end","call_id":"c","changes":{"/w/x.rs":{"update":{"unified_diff":"","move_path":null}}}}}"#;
        assert_eq!(codex_paths(old, cwd), vec![PathBuf::from("/w/x.rs")]);
        // 모델이 부른 apply_patch 줄은 아직 적용 전이라 세지 않는다.
        let call = r#"{"type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","input":"*** Begin Patch","changes":{}}}"#;
        assert!(codex_paths(call, cwd).is_empty());
    }

    #[test]
    fn tails_only_new_complete_lines() {
        let dir = temp("tail");
        let path = dir.join("s.jsonl");
        std::fs::write(&path, "old line\n").unwrap();
        let mut tails = Tails {
            // 지켜보기 전에 있던 기록이다.
            started: Some(SystemTime::now() + Duration::from_secs(60)),
            ..Default::default()
        };
        let t0 = Instant::now();
        let started = tails.started.unwrap();
        assert!(
            tails.read_new(&path, started, t0).is_empty(),
            "옛 줄을 읽었다"
        );
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        write!(file, "one\ntw").unwrap();
        assert_eq!(tails.read_new(&path, started, t0), vec!["one"]);
        assert!(tails.read_new(&path, started, t0).is_empty());
        write!(file, "o\nthree\n").unwrap();
        assert_eq!(tails.read_new(&path, started, t0), vec!["two", "three"]);
        // 오래 안 읽었으면 그새 쓴 것은 건너뛴다.
        writeln!(file, "stale").unwrap();
        assert!(tails.read_new(&path, started, t0 + TTL * 2).is_empty());
        writeln!(file, "fresh").unwrap();
        assert_eq!(tails.read_new(&path, started, t0 + TTL * 2), vec!["fresh"]);

        // 지켜보기 시작한 뒤 생긴 기록은 처음부터 읽는다.
        let new = dir.join("agent-a.jsonl");
        let before = SystemTime::now() - Duration::from_secs(60);
        std::fs::write(&new, "first\n").unwrap();
        assert_eq!(tails.read_new(&new, before, t0), vec!["first"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn poll_reads_claude_subagent_and_filters_root() {
        let dir = temp("poll");
        let root = dir.join("ws");
        std::fs::create_dir_all(root.join("src")).unwrap();
        let path = |p: &str| root.join(p).display().to_string();
        let session = dir.join("s.jsonl");
        let sub = dir.join("s/subagents");
        std::fs::create_dir_all(&sub).unwrap();
        let mut tails = Tails {
            started: Some(SystemTime::now() - Duration::from_secs(60)),
            ..Default::default()
        };
        let edit = |p: String| {
            tool("Edit", &format!(r#"{{"file_path":{}}}"#, serde_json::Value::from(p))) + "\n"
        };
        std::fs::write(
            &session,
            edit(path("src/a.rs")) + &edit("/etc/hosts".into()),
        )
        .unwrap();
        std::fs::write(sub.join("agent-x.jsonl"), edit(path("src/../b.rs"))).unwrap();
        let mut files = vec![session.clone()];
        crate::subagents::collect(&session.with_extension("").join("subagents"), &mut files);
        let now = Instant::now();
        let started = tails.started.unwrap();
        let found: Vec<PathBuf> = files
            .iter()
            .flat_map(|f| tails.read_new(f, started, now))
            .flat_map(|l| claude_paths(&l, &root))
            .filter_map(|p| inside(&p, &root))
            .collect();
        assert_eq!(found, vec![root.join("src/a.rs"), root.join("b.rs")]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reads_hook_edits_and_shell_windows() {
        let dir = temp("hook");
        let root = dir.join("ws");
        let wt = root.join(".claude/worktrees/a");
        std::fs::create_dir_all(wt.join("src")).unwrap();
        std::fs::write(wt.join(".git"), "gitdir: x\n").unwrap();
        std::fs::File::options()
            .write(true)
            .open(wt.join(".git"))
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(60))
            .unwrap();
        let log = dir.join("s.edits");
        let now = unix_ms(SystemTime::now());
        let line = |v: serde_json::Value| v.to_string() + "\n";
        let a = root.join("a.rs").display().to_string();
        std::fs::write(
            &log,
            line(serde_json::json!({"at": now - 60_000, "paths": ["/old.rs"]}))
                + &line(serde_json::json!({"at": now, "paths": [a]}))
                + &line(serde_json::json!({"at": now, "start": "b1"})),
        )
        .unwrap();
        let mut tails = Tails::default();
        // 지난 줄은 건너뛰고, 시작 줄은 편집이 아니다.
        assert_eq!(tails.read_hook(&log, &root, now), vec![root.join("a.rs")]);
        assert!(tails.read_hook(&log, &root, now).is_empty());
        // 워크트리 안에서 돈 셸 명령은 그 워크트리를 훑는다.
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(wt.join("src/x.rs"), "x").unwrap();
        let end = unix_ms(SystemTime::now());
        let shell = serde_json::json!({"at": end, "shell": [now, end], "cwd": wt.join("src")});
        let mut file = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
        file.write_all(line(shell.clone()).as_bytes()).unwrap();
        assert_eq!(tails.read_hook(&log, &root, end), vec![wt.join("src/x.rs")]);
        assert_eq!(shell_root(Some(&wt.join("src")), &root), wt);
        assert_eq!(shell_root(Some(Path::new("/elsewhere")), &root), root);
        assert_eq!(shell_root(None, &root), root);
        // 끝의 줄만 남기고 새로 쓰면 본 줄은 다시 내지 않고 새 줄만 낸다.
        let b = root.join("b.rs").display().to_string();
        std::fs::write(
            &log,
            line(shell) + &line(serde_json::json!({"at": end + 1, "paths": [b]})),
        )
        .unwrap();
        assert_eq!(tails.read_hook(&log, &root, end), vec![root.join("b.rs")]);
        // A rotation renames a new file over the record; one longer than the old offset is still seen.
        let c = root.join("c.rs").display().to_string();
        let old = std::fs::read_to_string(&log).unwrap();
        let padding = line(serde_json::json!({"at": end, "paths": ["/seen-before.rs"]})).repeat(4);
        let next = log.with_extension("next");
        let rotated = padding + &old + &line(serde_json::json!({"at": end + 2, "paths": [c]}));
        std::fs::write(&next, rotated).unwrap();
        std::fs::rename(&next, &log).unwrap();
        assert_eq!(tails.read_hook(&log, &root, end), vec![root.join("c.rs")]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn hook_and_transcript_report_one_edit() {
        let root = PathBuf::from("/w");
        let mut edits = Edits::default();
        let t0 = Instant::now();
        let found = |agent| Found {
            agent,
            root: root.clone(),
            path: root.join("a.rs"),
            tab: 0,
        };
        // 훅이 먼저, 세션 기록이 다음 갱신에 같은 파일을 알린다.
        edits.record(found(Agent::Claude), t0);
        edits.record(found(Agent::Claude), t0 + Duration::from_millis(500));
        assert_eq!(edits.list.len(), 1);
        // 한 번 읽을 때 두 곳(훅의 절대 경로, 기록의 상대 경로)에서 오면 한 줄로 낸다.
        let dir = temp("dedupe");
        let mut list = Vec::new();
        let paths = vec![dir.join("a.rs"), dir.join("src/../a.rs"), dir.join("b.rs")];
        add_unique(&mut list, Agent::Claude, &dir, 0, paths);
        let got: Vec<_> = list.iter().map(|f| f.path.clone()).collect();
        assert_eq!(got, vec![dir.join("a.rs"), dir.join("b.rs")]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn workspace_root_filter() {
        let dir = temp("root");
        let root = dir.join("ws");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "").unwrap();
        assert_eq!(
            inside(&root.join("src/./a.rs"), &root),
            Some(root.join("src/a.rs"))
        );
        assert_eq!(inside(&root.join("src/../../x.rs"), &root), None);
        assert_eq!(inside(Path::new("/etc/hosts"), &root), None);
        assert_eq!(inside(&root, &root), None);
        // 워크스페이스 아래 워크트리의 파일도 받는다.
        assert_eq!(
            inside(&root.join(".claude/worktrees/a/src/x.rs"), &root),
            Some(root.join(".claude/worktrees/a/src/x.rs"))
        );
        // 지워진 파일도 워크스페이스 안이면 받는다.
        assert_eq!(
            inside(&root.join("gone/x.rs"), &root),
            Some(root.join("gone/x.rs"))
        );
        // 워크스페이스 밖을 가리키는 링크는 뺀다. 안을 가리키는 링크로 들어온 경로는 받는다.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&dir, root.join("out")).unwrap();
            assert_eq!(inside(&root.join("out/other.rs"), &root), None);
            let alias = dir.join("alias");
            std::os::unix::fs::symlink(&root, &alias).unwrap();
            assert_eq!(
                inside(&alias.join("src/a.rs"), &alias),
                Some(root.join("src/a.rs"))
            );
            assert_eq!(
                inside(&alias.join("src/a.rs"), &root),
                Some(root.join("src/a.rs"))
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn expires_five_seconds_after_last_edit() {
        let t0 = Instant::now();
        let found = |p: &str| Found {
            agent: Agent::Claude,
            root: PathBuf::from("/w"),
            path: PathBuf::from(p),
            tab: 0,
        };
        let mut edits = Edits::default();
        edits.record(found("/w/a"), t0);
        edits.record(found("/w/b"), t0 + Duration::from_secs(1));
        assert!(!edits.expire(t0 + Duration::from_millis(4_900), true));
        // 다시 고치면 시간이 새로 시작되고 맨 앞으로 온다.
        edits.record(found("/w/a"), t0 + Duration::from_secs(4));
        assert_eq!(edits.list.len(), 2);
        assert_eq!(edits.list[0].path, PathBuf::from("/w/a"));
        assert!(!edits.expire(t0 + Duration::from_millis(5_500), true));
        // b는 6초에 흐려지고 다음 갱신에서 빠진다.
        assert!(edits.expire(t0 + Duration::from_secs(6), true));
        assert!(
            edits
                .list
                .iter()
                .any(|e| e.path == Path::new("/w/b") && e.leaving)
        );
        assert!(edits.expire(t0 + Duration::from_millis(6_500), true));
        assert_eq!(edits.list.len(), 1);
        assert!(!edits.list[0].leaving);
        // 동작 줄이기면 흐려지지 않고 바로 빠진다.
        assert!(edits.expire(t0 + Duration::from_secs(9), false));
        assert!(edits.list.is_empty());
    }

    /// A Codex tab's record is found under the (temporary) home and read for edits and shell runs.
    #[test]
    fn poll_follows_a_codex_record_and_its_shell_runs() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::poll_follows_a_codex_record_and_its_shell_runs"
        )) else {
            return;
        };
        let root = home.join("ws");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.rs"), "a").unwrap();
        std::fs::write(root.join("b.txt"), "b").unwrap();
        let sessions = home.join(".codex/sessions/2026");
        std::fs::create_dir_all(&sessions).unwrap();
        let line = |v: serde_json::Value| v.to_string() + "\n";
        let record = line(serde_json::json!({"type": "session_meta", "payload": {"cwd": root}}))
            + &line(serde_json::json!({"type": "event_msg", "payload": {"type": "patch_apply_end", "changes": {"a.rs": {}}}}))
            + &line(serde_json::json!({"timestamp": "1970-01-01T00:00:01Z", "type": "response_item", "payload": {"type": "function_call", "name": "exec_command", "call_id": "c1"}}))
            + &line(serde_json::json!({"type": "response_item", "payload": {"type": "function_call_output", "call_id": "c1"}}));
        std::fs::write(sessions.join("r.jsonl"), record).unwrap();
        let mut tails = Tails {
            started: Some(SystemTime::now() - Duration::from_secs(60)),
            ..Default::default()
        };
        let target = |agent| Target {
            agent,
            root: root.clone(),
            cwd: root.clone(),
            pid: None,
            tab: 3,
        };
        let mut found: Vec<PathBuf> = tails
            .poll(&[target(Agent::Codex), target(Agent::Claude)])
            .into_iter()
            .map(|f| {
                assert_eq!((f.agent, f.tab), (Agent::Codex, 3));
                f.path
            })
            .collect();
        found.sort();
        assert_eq!(found, [root.join("a.rs"), root.join("b.txt")]);
        assert_eq!(tails.watched.len(), 1, "a Claude tab without a process has no record");
        // Nothing new: the cached record is read from where it stopped.
        assert!(tails.poll(&[target(Agent::Codex)]).is_empty());
    }

    #[test]
    fn odd_lines_and_files_give_nothing() {
        assert!(codex_paths("{\"changes\" broken", Path::new("/w")).is_empty());
        let not_map = r#"{"type":"event_msg","payload":{"type":"patch_apply_end","changes":[]}}"#;
        assert!(codex_paths(not_map, Path::new("/w")).is_empty());
        assert!(shell_events("{\"call\" broken", Agent::Codex).is_empty());
        let other = r#"{"type":"event_msg","payload":{"type":"function_call","call_id":"c"}}"#;
        assert!(shell_events(other, Agent::Codex).is_empty());
        let local = r#"{"timestamp":"1970-01-01T00:00:01Z","type":"response_item","payload":{"type":"local_shell_call","call_id":"l1"}}"#;
        assert_eq!(
            shell_events(local, Agent::Codex),
            vec![Shell::Start("l1".into(), SystemTime::UNIX_EPOCH + Duration::from_secs(1))]
        );
        let dir = temp("odd");
        // Missing files and a line with no end yet.
        let mut tails = Tails::default();
        assert!(tails.read_hook(&dir.join("none.edits"), &dir, 0).is_empty());
        assert!(tails.read_new(&dir.join("none.jsonl"), SystemTime::now(), Instant::now()).is_empty());
        assert_eq!(read_lines(&dir.join("none"), 0, 10), (Vec::new(), 0));
        std::fs::write(dir.join("part"), "no newline").unwrap();
        assert_eq!(read_lines(&dir.join("part"), 0, 10), (Vec::new(), 0));
        // A folder that cannot be read is skipped.
        assert!(changed_since(&dir.join("none"), SystemTime::UNIX_EPOCH).is_empty());
        // Relative paths resolve against nothing.
        assert_eq!(resolve(Path::new("a/../b")), PathBuf::from("b"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
