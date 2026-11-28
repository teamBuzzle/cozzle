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
    Claude,
    Codex,
    Graph,
}

impl TabKind {
    pub const ALL: [TabKind; 4] = [
        TabKind::Shell,
        TabKind::Claude,
        TabKind::Codex,
        TabKind::Graph,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TabKind::Shell => "터미널",
            TabKind::Claude => "Claude",
            TabKind::Codex => "Codex",
            TabKind::Graph => "Git 그래프",
        }
    }

    pub fn menu_label(self) -> &'static str {
        match self {
            TabKind::Claude => "Claude Code",
            other => other.label(),
        }
    }

    pub fn is_agent(self) -> bool {
        matches!(self, TabKind::Claude | TabKind::Codex)
    }

    /// 탭이 셸을 연 뒤 바로 입력할 명령. 에이전트가 끝나도 셸은 남는다.
    pub fn startup_command(self) -> Option<&'static str> {
        match self {
            TabKind::Claude => Some("claude\n"),
            TabKind::Codex => Some("codex\n"),
            TabKind::Shell | TabKind::Graph => None,
        }
    }

    pub fn has_terminal(self) -> bool {
        self != TabKind::Graph
    }
}

static NEXT_TAB_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub struct Tab {
    /// 탭을 닫아 순서가 바뀌어도 같은 탭을 찾을 수 있게 붙이는 번호.
    pub id: usize,
    pub kind: TabKind,
    pub cwd: PathBuf,
    /// 에이전트 탭이 작업 중인 브랜치. 에이전트가 아니면 비운다.
    pub branch: Option<String>,
    /// 처음 화면에 보일 때 만든다. Git 그래프 탭은 비운다.
    pub terminal: Option<gpui_kit::Entity<gpui_cn::terminal::TerminalState>>,
    /// Git 그래프 탭의 커밋. 처음 보일 때 읽는다.
    pub graph: Option<crate::graph::GraphState>,
}

impl Tab {
    pub fn new(kind: TabKind, cwd: PathBuf) -> Self {
        let branch = if kind.is_agent() {
            git_branch(&cwd)
        } else {
            None
        };
        Self {
            id: NEXT_TAB_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            kind,
            cwd,
            branch,
            terminal: None,
            graph: None,
        }
    }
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
        for tab in &mut self.tabs {
            if tab.kind.is_agent() {
                tab.branch = git_branch(&tab.cwd);
            }
        }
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

pub fn git_branch(dir: &Path) -> Option<String> {
    let name = git(dir, &["rev-parse", "--abbrev-ref", "HEAD"])?
        .trim()
        .to_string();
    (!name.is_empty()).then_some(name)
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
    fn parses_porcelain_status() {
        let changes = parse_status(" M src/main.rs\nA  src/app.rs\n?? notes.md\n");
        let got: Vec<(char, &str)> = changes.iter().map(|c| (c.code, c.path.as_str())).collect();
        assert_eq!(
            got,
            vec![('M', "src/main.rs"), ('A', "src/app.rs"), ('?', "notes.md")]
        );
    }
}
