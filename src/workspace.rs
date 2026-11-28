//! 워크스페이스·탭·파일 트리·Git 상태.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 한 워크스페이스의 파일 트리가 한 번에 펼칠 수 있는 최대 줄 수.
/// 거대한 node_modules를 펼쳐도 화면이 멈추지 않게 막는다.
const MAX_FILE_ROWS: usize = 2000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TabKind {
    Shell,
    Browser,
    Graph,
    /// 파일 편집. 새 탭 메뉴에는 없고 파일 목록·`cozzle open`으로만 연다.
    Editor,
}

impl TabKind {
    pub const ALL: [TabKind; 3] = [TabKind::Shell, TabKind::Browser, TabKind::Graph];

    pub fn label(self) -> &'static str {
        match self {
            TabKind::Shell => "터미널",
            TabKind::Browser => "브라우저",
            TabKind::Graph => "Git 그래프",
            TabKind::Editor => "편집기",
        }
    }
}

static NEXT_TAB_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub struct Tab {
    /// 탭을 닫아 순서가 바뀌어도 같은 탭을 찾을 수 있게 붙이는 번호.
    pub id: usize,
    pub kind: TabKind,
    pub cwd: PathBuf,
    /// 사용자가 붙인 이름. 없으면 종류나 페이지 제목을 쓴다.
    pub title: Option<String>,
    /// 터미널이 열리자마자 입력할 명령. 세션을 이어서 열 때 쓴다.
    pub startup: Option<String>,
    /// 브라우저가 처음 열 주소. 세션을 복원할 때 쓴다.
    pub url: Option<String>,
    /// 처음 화면에 보일 때 만든다. Git 그래프 탭은 비운다.
    pub terminal: Option<gpui_kit::Entity<gpui_cn::terminal::TerminalState>>,
    /// 브라우저 탭의 페이지. 처음 보일 때 만든다.
    pub browser: Option<gpui_kit::Entity<crate::browser::Browser>>,
    /// Git 그래프 탭의 커밋. 처음 보일 때 읽는다.
    pub graph: Option<crate::graph::GraphState>,
    /// 편집 탭이 여는 파일.
    pub file: Option<PathBuf>,
    /// 편집 탭의 글. 처음 보일 때 파일을 읽어 만든다.
    pub editor: Option<gpui_kit::Entity<gpui_kit::component::input::EditorState>>,
    /// 저장하지 않은 변경이 있는지.
    pub dirty: bool,
}

impl Tab {
    pub fn new(kind: TabKind, cwd: PathBuf) -> Self {
        Self {
            id: NEXT_TAB_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            kind,
            cwd,
            title: None,
            startup: None,
            url: None,
            terminal: None,
            browser: None,
            graph: None,
            file: None,
            editor: None,
            dirty: false,
        }
    }
}

/// 편집 탭이 여는 가장 큰 파일.
const MAX_EDIT_BYTES: u64 = 2 * 1024 * 1024;

/// 편집 탭에 띄울 글을 읽는다. 너무 크거나 글자가 아닌 파일은 열지 않는다.
pub fn read_text(path: &Path) -> Result<String, String> {
    let size = fs::metadata(path)
        .map_err(|e| format!("파일을 읽지 못했습니다: {e}"))?
        .len();
    if size > MAX_EDIT_BYTES {
        return Err(format!(
            "{:.1}MB라 열지 않습니다 (2MB까지)",
            size as f64 / 1024. / 1024.
        ));
    }
    let bytes = fs::read(path).map_err(|e| format!("파일을 읽지 못했습니다: {e}"))?;
    if bytes.contains(&0) {
        return Err("글자 파일이 아닙니다".into());
    }
    String::from_utf8(bytes).map_err(|_| "UTF-8 글자 파일이 아닙니다".into())
}

pub struct Workspace {
    pub name: String,
    pub root: PathBuf,
    pub tabs: Vec<Tab>,
    pub open: bool,
    pub expanded: HashSet<PathBuf>,
    pub changes: Vec<Change>,
}

impl Workspace {
    pub fn open(root: PathBuf) -> Self {
        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.to_string_lossy().into_owned());
        let changes = git_status(&root);
        Self {
            name,
            tabs: vec![Tab::new(TabKind::Shell, root.clone())],
            root,
            open: true,
            expanded: HashSet::new(),
            changes,
        }
    }

    pub fn refresh_git(&mut self) {
        self.changes = git_status(&self.root);
    }

    pub fn toggle_dir(&mut self, path: &Path) {
        if !self.expanded.remove(path) {
            self.expanded.insert(path.to_path_buf());
        }
    }

    pub fn file_rows(&self) -> Vec<FileRow> {
        let mut rows = Vec::new();
        push_dir(&self.root, 0, &self.expanded, &mut rows);
        rows
    }
}

pub struct FileRow {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
}

fn push_dir(dir: &Path, depth: usize, expanded: &HashSet<PathBuf>, rows: &mut Vec<FileRow>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    let mut entries: Vec<(String, PathBuf, bool)> = read
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".git" || name == ".DS_Store" {
                return None;
            }
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            Some((name, entry.path(), is_dir))
        })
        .collect();
    entries.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    });

    for (name, path, is_dir) in entries {
        if rows.len() >= MAX_FILE_ROWS {
            return;
        }
        let is_open = is_dir && expanded.contains(&path);
        rows.push(FileRow {
            path: path.clone(),
            name,
            depth,
            is_dir,
            expanded: is_open,
        });
        if is_open {
            push_dir(&path, depth + 1, expanded, rows);
        }
    }
}

#[derive(Clone)]
pub struct Change {
    pub path: String,
    pub code: char,
}

impl Change {
    pub fn label(&self) -> &'static str {
        match self.code {
            'A' => "추가",
            'D' => "삭제",
            'R' => "이름 변경",
            '?' => "새 파일",
            _ => "수정",
        }
    }
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// git을 돌려 성공하면 표준 출력, 실패하면 오류 메시지를 돌려준다.
fn git_result(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .map_err(|e| format!("git을 실행하지 못했습니다: {e}"))?;
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_owned();
    if output.status.success() {
        Ok(text(&output.stdout))
    } else {
        Err(text(&output.stderr))
    }
}

/// 검색 결과 한 줄.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: String,
    pub line: usize,
    pub text: String,
}

/// 검색 결과를 이만큼만 보여 준다.
const MAX_HITS: usize = 500;

/// 추적 중이거나 무시되지 않은 새 파일에서 대소문자 구분 없이 글자 그대로 찾는다.
/// 팀원 누구에게나 있는 git만 쓴다.
pub fn search(root: &Path, query: &str) -> Result<Vec<Hit>, String> {
    match git_result(
        root,
        &["grep", "-n", "-I", "-i", "-F", "--untracked", "-e", query],
    ) {
        Ok(out) => Ok(parse_hits(&out)),
        // git grep은 찾은 게 없으면 메시지 없이 실패한다.
        Err(message) if message.is_empty() => Ok(Vec::new()),
        Err(message) => Err(message),
    }
}

fn parse_hits(out: &str) -> Vec<Hit> {
    out.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, ':');
            let path = parts.next()?.to_owned();
            let line = parts.next()?.parse().ok()?;
            let text = parts.next()?.trim().chars().take(200).collect();
            Some(Hit { path, line, text })
        })
        .take(MAX_HITS)
        .collect()
}

/// 모든 변경을 올리고 커밋한다. 훅은 그대로 돈다.
pub fn commit_all(root: &Path, message: &str) -> Result<String, String> {
    git_result(root, &["add", "--all"])?;
    git_result(root, &["commit", "--message", message])
}

pub fn push(root: &Path) -> Result<String, String> {
    git_result(root, &["push"]).map(|out| {
        if out.is_empty() {
            "올렸습니다".into()
        } else {
            out
        }
    })
}

pub fn git_status(dir: &Path) -> Vec<Change> {
    git(dir, &["status", "--porcelain=v1"])
        .map(|out| parse_status(&out))
        .unwrap_or_default()
}

fn parse_status(out: &str) -> Vec<Change> {
    out.lines()
        .filter(|line| line.len() > 3)
        .map(|line| {
            let mut codes = line.chars();
            let staged = codes.next().unwrap_or(' ');
            let unstaged = codes.next().unwrap_or(' ');
            let code = if staged == '?' {
                '?'
            } else if staged != ' ' {
                staged
            } else {
                unstaged
            };
            Change {
                path: line[3..].to_string(),
                code,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commits_all_changes_and_searches() {
        let dir = std::env::temp_dir().join(format!("cozzle-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        git_result(&dir, &["init", "-q"]).unwrap();
        git_result(&dir, &["config", "user.email", "test@example.com"]).unwrap();
        git_result(&dir, &["config", "user.name", "Test"]).unwrap();
        fs::write(dir.join("a.txt"), "Hello Cozzle\n").unwrap();

        assert_eq!(search(&dir, "cozzle").unwrap()[0].line, 1);
        assert!(search(&dir, "없는 낱말").unwrap().is_empty());
        assert!(commit_all(&dir, "").is_err());
        commit_all(&dir, "첫 커밋").unwrap();
        assert!(git_status(&dir).is_empty());
        assert_eq!(
            git_result(&dir, &["log", "--format=%s"]).unwrap(),
            "첫 커밋"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_only_small_text_files() {
        let dir = std::env::temp_dir().join(format!("cozzle-read-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let text = dir.join("a.rs");
        fs::write(&text, "fn main() {}\n").unwrap();
        assert_eq!(read_text(&text).unwrap(), "fn main() {}\n");
        let binary = dir.join("a.png");
        fs::write(&binary, [0x89, b'P', 0, 1]).unwrap();
        assert!(read_text(&binary).is_err());
        let big = dir.join("big.txt");
        fs::write(&big, vec![b'a'; MAX_EDIT_BYTES as usize + 1]).unwrap();
        assert!(read_text(&big).unwrap_err().contains("MB"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parses_grep_hits() {
        let hits = parse_hits("src/a.rs:12:    let x = 1;\nREADME.md:3:a:b");
        assert_eq!(hits[0].path, "src/a.rs");
        assert_eq!(hits[0].line, 12);
        assert_eq!(hits[0].text, "let x = 1;");
        assert_eq!(hits[1].text, "a:b");
    }

    #[test]
    fn parses_porcelain_status() {
        let changes = parse_status(" M src/main.rs\nA  src/app.rs\n?? notes.md\n");
        let got: Vec<(char, &str)> = changes.iter().map(|c| (c.code, c.path.as_str())).collect();
        assert_eq!(
            got,
            vec![('M', "src/main.rs"), ('A', "src/app.rs"), ('?', "notes.md")]
        );
    }
}
