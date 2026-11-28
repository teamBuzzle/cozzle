//! 파일 패널 아래 "AI 편집 중" 목록. 탭에서 도는 에이전트가 방금 고친 파일.
//!
//! 사용자가 직접 고친 파일이 섞이지 않게 파일 감시 대신 에이전트의 세션 기록을 읽는다.
//! - Claude Code: `tool_use`의 `Edit`·`MultiEdit`·`Write`·`NotebookEdit`(`file_path`·`notebook_path`).
//!   서브에이전트 기록(`<세션>/subagents/**/agent-*.jsonl`)도 본다.
//! - Codex: `event_msg`의 `changes`(경로 → 바뀜). 지금 판은 `item_completed`의 `item.changes`(`FileChange`),
//!   옛 판은 `patch_apply_begin`·`patch_apply_end`의 `changes`. 옮긴 파일은 `move_path`.
//!
//! 기록은 지난번에 읽은 자리부터 새로 붙은 바이트만 읽는다. 끝나지 않은 줄은 다음에 읽는다.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

use crate::sessions::{self, Agent};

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
}

/// 기록에서 찾은 편집 한 건. `path`는 정리한 절대 경로다.
#[derive(Clone, PartialEq, Debug)]
pub struct Found {
    pub agent: Agent,
    pub root: PathBuf,
    pub path: PathBuf,
}

/// 기록 파일마다 읽은 자리.
#[derive(Default)]
pub struct Tails {
    offsets: HashMap<PathBuf, (u64, Instant)>,
    /// (프로세스 번호, 작업 폴더) → (찾은 때, 그 Codex가 쓰는 기록).
    codex: HashMap<(Option<u32>, PathBuf), (Instant, Option<PathBuf>)>,
    started: Option<SystemTime>,
    /// 지난번에 읽은 (프로세스 번호, 기록 파일, 읽은 자리). 화면 상태 덤프가 쓴다.
    pub watched: Vec<(Option<u32>, PathBuf, u64)>,
}

impl Tails {
    /// 터미널마다 기록의 새 줄을 읽어 편집을 찾는다.
    pub fn poll(&mut self, targets: &[Target]) -> Vec<Found> {
        let started = *self.started.get_or_insert_with(SystemTime::now);
        let now = Instant::now();
        let mut found = Vec::new();
        self.watched.clear();
        for target in targets {
            for file in self.files(target, now) {
                let lines = self.read_new(&file, started, now);
                let offset = self.offsets.get(&file).map_or(0, |(o, _)| *o);
                self.watched.push((target.pid, file.clone(), offset));
                for line in lines {
                    let paths = match target.agent {
                        Agent::Claude => claude_paths(&line, &target.cwd),
                        Agent::Codex => codex_paths(&line, &target.cwd),
                    };
                    found.extend(paths.into_iter().filter_map(|p| {
                        Some(Found {
                            agent: target.agent,
                            path: inside(&p, &target.root)?,
                            root: target.root.clone(),
                        })
                    }));
                }
            }
        }
        found
    }

    fn files(&mut self, target: &Target, now: Instant) -> Vec<PathBuf> {
        match target.agent {
            Agent::Claude => {
                let session = match target.pid {
                    Some(pid) => crate::subagents::session_file(pid, &target.cwd),
                    None => sessions::latest_file(Agent::Claude, &target.cwd),
                };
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
        if let Ok(real) = base.canonicalize() {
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
    use std::io::Write;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cozzle-edits-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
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
        let edit = |p: String| tool("Edit", &format!(r#"{{"file_path":"{p}"}}"#)) + "\n";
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
}
