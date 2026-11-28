//! Claude Code·Codex가 디스크에 남긴 세션 기록을 읽는다.
//!
//! Claude Code: `~/.claude/projects/<경로를 '-'로 바꾼 이름>/<세션>.jsonl`
//! Codex: `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` (첫 줄 `session_meta`에 cwd)

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

const MAX_SESSIONS: usize = 50;
const TITLE_CHARS: usize = 80;

#[derive(Clone, Copy, PartialEq, Eq)]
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
    pub agent: Agent,
    pub title: String,
    pub workspace: String,
    pub branch: Option<String>,
    pub modified: SystemTime,
    pub messages: usize,
    /// 도구가 붙인 세션 번호. 이어서 열 때 쓴다.
    pub id: String,
    /// 세션을 시작한 폴더.
    pub cwd: PathBuf,
}

impl Session {
    /// 터미널에 입력하면 이 세션을 이어서 여는 명령. 번호에 셸 특수 문자가 있으면 만들지 않는다.
    pub fn resume_command(&self) -> Option<String> {
        let safe = !self.id.is_empty()
            && self
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        safe.then(|| match self.agent {
            Agent::Claude => format!("claude --resume {}\n", self.id),
            Agent::Codex => format!("codex resume {}\n", self.id),
        })
    }
}

pub fn load(roots: &[PathBuf]) -> Vec<Session> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    let mut sessions: Vec<Session> = roots
        .iter()
        .flat_map(|root| claude_sessions(&home, root))
        .chain(codex_sessions(&home, roots))
        .collect();
    sessions.sort_by_key(|s| std::cmp::Reverse(s.modified));
    sessions.truncate(MAX_SESSIONS);
    sessions
}

/// 이 폴더에서 가장 최근에 쓴 세션 번호. 다시 켤 때 이어서 열려고 쓴다.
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

/// 이 폴더에서 가장 최근에 고친 세션 기록 파일.
pub fn latest_file(agent: Agent, cwd: &Path) -> Option<PathBuf> {
    let home = home_dir()?;
    let files: Vec<PathBuf> = match agent {
        Agent::Claude => fs::read_dir(claude_project_dir(&claude_dir(&home), cwd))
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
            .collect(),
        Agent::Codex => {
            let mut files = Vec::new();
            collect_jsonl(&home.join(".codex").join("sessions"), &mut files);
            files
                .into_iter()
                .filter(|p| {
                    json_lines(p)
                        .next()
                        .and_then(|meta| meta.pointer("/payload/cwd")?.as_str().map(PathBuf::from))
                        .is_some_and(|c| c == cwd)
                })
                .collect()
        }
    };
    files
        .into_iter()
        .filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p)))
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, p)| p)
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

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn workspace_name(root: &Path) -> String {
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

/// Claude Code는 영문자·숫자가 아닌 글자를 모두 '-'로 바꿔 폴더 이름을 만든다.
pub fn claude_project_dir(claude: &Path, root: &Path) -> PathBuf {
    let encoded: String = root
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    claude.join("projects").join(encoded)
}

fn claude_sessions(home: &Path, root: &Path) -> Vec<Session> {
    let Ok(read) = fs::read_dir(claude_project_dir(&claude_dir(home), root)) else {
        return Vec::new();
    };
    read.flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .filter_map(|path| read_claude(&path, root))
        .collect()
}

fn read_claude(path: &Path, root: &Path) -> Option<Session> {
    let modified = fs::metadata(path).and_then(|m| m.modified()).ok()?;
    let mut title = None;
    let mut branch = None;
    let mut messages = 0;
    for value in json_lines(path) {
        let kind = value.get("type").and_then(Value::as_str);
        if !matches!(kind, Some("user" | "assistant")) {
            continue;
        }
        messages += 1;
        if title.is_none()
            && kind == Some("user")
            && let Some(text) = value.pointer("/message/content").and_then(Value::as_str)
        {
            title = prompt_title(text);
            branch = value
                .get("gitBranch")
                .and_then(Value::as_str)
                .map(str::to_string);
        }
    }
    Some(Session {
        agent: Agent::Claude,
        title: title?,
        workspace: workspace_name(root),
        branch: branch.filter(|b| b != "HEAD"),
        modified,
        messages,
        id: path.file_stem()?.to_string_lossy().into_owned(),
        cwd: root.to_path_buf(),
    })
}

fn codex_sessions(home: &Path, roots: &[PathBuf]) -> Vec<Session> {
    let mut files = Vec::new();
    collect_jsonl(&home.join(".codex").join("sessions"), &mut files);
    files
        .iter()
        .filter_map(|path| read_codex(path, roots))
        .collect()
}

fn collect_jsonl(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_jsonl(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "jsonl") {
            out.push(path);
        }
    }
}

fn read_codex(path: &Path, roots: &[PathBuf]) -> Option<Session> {
    let mut lines = json_lines(path);
    let meta = lines.next()?;
    let cwd = PathBuf::from(meta.pointer("/payload/cwd")?.as_str()?);
    let root = roots.iter().find(|root| cwd.starts_with(root))?;
    let modified = fs::metadata(path).and_then(|m| m.modified()).ok()?;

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
    Some(Session {
        agent: Agent::Codex,
        title: title?,
        workspace: workspace_name(root),
        branch: meta
            .pointer("/payload/git/branch")
            .and_then(Value::as_str)
            .map(str::to_string),
        modified,
        messages,
        id: meta
            .pointer("/payload/id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        cwd,
    })
}

pub fn json_lines(path: &Path) -> impl Iterator<Item = Value> {
    File::open(path)
        .ok()
        .map(BufReader::new)
        .into_iter()
        .flat_map(|reader| reader.lines().map_while(Result::ok))
        .filter_map(|line| serde_json::from_str(&line).ok())
}

/// 시스템이 끼워 넣은 `<...>` 메시지는 제목으로 쓰지 않는다.
fn prompt_title(text: &str) -> Option<String> {
    let line = text.trim().lines().next()?.trim();
    if line.is_empty() || line.starts_with('<') {
        return None;
    }
    Some(line.chars().take(TITLE_CHARS).collect())
}

pub fn time_ago(time: SystemTime) -> String {
    let secs = SystemTime::now()
        .duration_since(time)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    match secs {
        0..60 => "방금".into(),
        60..3_600 => format!("{}분 전", secs / 60),
        3_600..86_400 => format!("{}시간 전", secs / 3_600),
        86_400..172_800 => "어제".into(),
        _ => format!("{}일 전", secs / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_command_refuses_unsafe_ids() {
        let mut session = Session {
            agent: Agent::Claude,
            title: String::new(),
            workspace: String::new(),
            branch: None,
            modified: SystemTime::UNIX_EPOCH,
            messages: 0,
            id: "3031c0fd-222b".into(),
            cwd: PathBuf::new(),
        };
        assert_eq!(
            session.resume_command().unwrap(),
            "claude --resume 3031c0fd-222b\n"
        );
        session.id = "x; rm -rf ~".into();
        assert_eq!(session.resume_command(), None);
        session.agent = Agent::Codex;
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
    fn skips_system_prompts() {
        assert_eq!(prompt_title("<command-name>x</command-name>"), None);
        assert_eq!(
            prompt_title("  블록 검색 고쳐줘\n둘째 줄"),
            Some("블록 검색 고쳐줘".into())
        );
    }
}
