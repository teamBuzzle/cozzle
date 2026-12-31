//! 워크스페이스·탭·파일 트리·Git 상태.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError};

use crate::i18n::{tr, tr_args};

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
    /// 서브에이전트 진행 보기. 사이드바의 서브에이전트 행으로만 연다. `file`이 그 기록 파일이다.
    Subagent,
    /// The files of a server, over SFTP. Opened from an SSH login or a remote workspace.
    Files,
}

impl TabKind {
    pub const ALL: [TabKind; 3] = [TabKind::Shell, TabKind::Browser, TabKind::Graph];

    pub fn label(self) -> &'static str {
        match self {
            TabKind::Shell => tr("ws.tab.shell"),
            TabKind::Browser => tr("ws.tab.browser"),
            TabKind::Graph => tr("ws.tab.graph"),
            TabKind::Editor => tr("ws.tab.editor"),
            TabKind::Subagent => tr("ws.tab.subagent"),
            TabKind::Files => tr("ws.tab.files"),
        }
    }
}

static NEXT_TAB_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A problem with an editor tab's file, shown in a bar above the editor.
#[derive(Clone, Debug, PartialEq)]
pub enum FileNotice {
    /// The file changed on disk while the tab had unsaved changes.
    Changed,
    /// Saving failed: a plain reason and the system's own message.
    SaveFailed { reason: String, raw: String },
}

/// How a tab has been used, saved with the session.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Use {
    /// A `cozzle` command opened it, not the user.
    pub made: bool,
    /// The user typed or clicked in it.
    pub user: bool,
    /// Agent terminal tab that used it last, and when (milliseconds since 1970).
    pub by: Option<usize>,
    pub at: u64,
    /// Page address where an agent left a form or a sign-in unfinished.
    pub held: Option<String>,
}

pub struct Tab {
    /// 탭을 닫아 순서가 바뀌어도 같은 탭을 찾을 수 있게 붙이는 번호.
    pub id: usize,
    /// Random key kept across restarts (`id` may change on restore and is reused later). Names the
    /// tab's agent turn checkpoints.
    pub key: String,
    pub kind: TabKind,
    pub cwd: PathBuf,
    /// 사용자가 붙인 이름. 없으면 종류나 페이지 제목을 쓴다.
    pub title: Option<String>,
    /// 터미널이 열리자마자 입력할 명령. 세션을 이어서 열 때 쓴다.
    pub startup: Option<String>,
    /// 브라우저가 처음 열 주소. 세션을 복원할 때 쓴다.
    pub url: Option<String>,
    /// Drawings saved for `url`; the browser takes them when it is made.
    pub drawings: Vec<serde_json::Value>,
    /// 처음 화면에 보일 때 만든다. Git 그래프 탭은 비운다.
    pub terminal: Option<gpui_kit::Entity<gpui_cn::terminal::TerminalState>>,
    /// 브라우저 탭의 페이지. 처음 보일 때 만든다.
    pub browser: Option<gpui_kit::Entity<crate::browser::Browser>>,
    /// Named browser session (`browser open --session`): the tab's cookies and storage are kept
    /// apart from the default store. Saved; fixed when the tab is made.
    pub browser_session: Option<String>,
    /// Git 그래프 탭의 커밋. 처음 보일 때 읽는다.
    pub graph: Option<crate::graph::GraphState>,
    /// Git 그래프 탭에서 고른 저장소. 없으면 탭 폴더로 정한다.
    pub repo: Option<PathBuf>,
    /// 편집 탭이 여는 파일.
    pub file: Option<PathBuf>,
    /// 편집 탭의 글. 처음 보일 때 파일을 읽어 만든다.
    pub editor: Option<gpui_kit::Entity<gpui_kit::component::input::EditorState>>,
    /// The picture of an image file. An SVG has `editor` too, and `markdown_view` picks which one shows.
    pub media: Option<gpui_kit::Entity<crate::media_view::MediaView>>,
    /// The view of a `Files` tab. Made when it is first shown or used.
    pub files: Option<gpui_kit::Entity<crate::sftp_view::FilesView>>,
    /// 저장하지 않은 변경이 있는지.
    pub dirty: bool,
    /// 미리보기 탭. 파일 목록에서 한 번 누른 파일을 열고, 다른 파일을 누르면 그 자리에 바뀐다.
    /// 고치거나 저장하거나 두 번 누르거나 옮기면 고정 탭이 된다. 워크스페이스에 하나.
    pub preview: bool,
    /// 마크다운 편집 탭을 렌더링한 문서로 보는지. 끄면 글을 고친다.
    pub markdown_view: bool,
    /// 마크다운 보기에서 원격 이미지를 불러오기로 한 파일. 기본은 막는다.
    /// 경로에 묶어 두어 미리보기 탭에 다른 파일이 열리면 다시 막힌다.
    pub remote_images: Option<PathBuf>,
    /// 편집기에 읽어 들이거나 저장한 때의 파일 수정 시각. 디스크에서 바뀐 것을 알아챈다.
    pub modified: Option<std::time::SystemTime>,
    /// 터미널 앞에서 셸이 아닌 프로그램이 돌고 있는지. 닫기 전에 묻는다.
    pub busy: bool,
    /// tmux 창에 붙어 보는 터미널 탭이면 그 창(`subagents::Pane::key`). 같은 팀원을 다시 누르면 이 탭으로 간다.
    pub attach: Option<String>,
    /// 업데이트로 다시 켰을 때: 터미널 새 프롬프트 앞에 흐리게 다시 보일 줄들.
    pub replay: Vec<String>,
    /// 업데이트로 다시 켰을 때: 저장하지 않았던 편집 글. 편집기를 만들 때 파일 대신 쓴다.
    pub recovered: Option<String>,
    /// The text came back from the last run, and the server has not said yet whether its file changed.
    pub unchecked: bool,
    /// File problem bar above the editor, and whether its details are open.
    pub file_notice: Option<FileNotice>,
    pub notice_details: bool,
    /// 편집기를 만들면 커서를 둘 자리(줄, 칸).
    pub cursor: Option<(u32, u32)>,
    /// 다시 붙을 터미널 호스트의 터미널 번호(세션 복원).
    pub pty: Option<u64>,
    /// Columns and rows its terminal had before the restart.
    pub size: Option<(u16, u16)>,
    /// 에이전트 팀 팀원 탭이면 리더 탭 id(tmux_shim). 저장하지 않고, 리더를 닫으면 함께 닫는다.
    pub leader: Option<usize>,
    /// Browser tab whose page opened this one's. Not saved.
    pub opener: Option<usize>,
    /// It opened as a pop-up over a page. While it still shows there, `leader` names that page's tab. Not saved.
    pub is_popup: bool,
    /// Terminal tab whose agent created this tab with `cozzle tab new`. That agent may type into it
    /// without asking.
    pub spawned_by: Option<usize>,
    /// "Allow for This Tab" answers for typing into this tab (`tab_control::grant`). Saved like
    /// `spawned_by`, but one holds only while both shells it was given for live.
    pub grants: Vec<String>,
    /// Secret the tab's shell gets as `COZZLE_TAB_KEY`. A `cozzle` call that sends it proves it comes
    /// from this tab, because `COZZLE_TAB` alone can be set to any number. Not saved: a shell that
    /// outlives an app restart keeps an old key and counts as unverified.
    pub input_key: String,
    /// Agent terminal tabs that drove this tab through `cozzle` (created, opened or used it), oldest
    /// first, with the agent's `agent_cli` id. Saved like `spawned_by`, kept only for agent tabs that
    /// come back under the same id.
    pub agents: Vec<(usize, &'static str)>,
    /// Who opened, used and touched the tab. Decides whether an agent may take it over (`tab_reuse`).
    pub used: Use,
    /// `tab new --run`으로 띄운 명령. 같은 폴더·같은 명령의 `tab new`가 이 탭을 다시 쓴다.
    pub run: Option<String>,    /// Extra environment for the shell, such as the fan-out prompt (`COZZLE_PROMPT`). Not saved.
    pub env: Vec<(String, String)>,
    /// Set for an agent in a container: the terminal runs the container. Not saved; dropping it removes
    /// the container.
    pub container: Option<crate::container::Running>,
    /// Opened by a command that closes it at its end (`browser read`). Not saved, so it never comes back.
    pub temporary: bool,
    /// Set for a tab that signs in over SSH and needs more than its workspace says.
    pub ssh: Option<SshTab>,
    /// The sub-workspace (`Workspace::subs`) it is in, by name. None: directly in the workspace. Saved.
    pub sub: Option<String>,
    /// `sub` is decided. A new tab gets its place at the next `Workspace::place_new_tabs`.
    pub placed: bool,
}

/// A named group of tabs in a workspace, shown under it in the sidebar (`sub_workspace`).
#[derive(Clone, Debug, PartialEq)]
pub struct Sub {
    pub name: String,
    pub open: bool,
    /// Its tabs that the panes showed when it was last in view, the one with the keyboard first.
    pub shown: Vec<usize>,
}

#[derive(Default)]
pub struct SshTab {
    /// `ssh_auth::start` runs in the background. The program does not start yet.
    pub starting: bool,
    /// What that gave: the program to start now.
    pub ready: Option<crate::ssh_auth::Launch>,
    /// The card that asks to use the login is open. The program does not start.
    pub asking: bool,
    /// The user said no on that card. Saved, so a restart does not ask again.
    pub declined: bool,
    /// The login of an `sftp` prompt or a Files tab, or None for a tab of a remote workspace. Saved.
    pub sftp: Option<crate::ssh_logins::SshLogin>,
    /// The login of a terminal opened with Connect in a workspace that is not that server's remote
    /// workspace, so it stays where the user works. Saved.
    pub login: Option<crate::ssh_logins::SshLogin>,
}

impl SshTab {
    /// The saved login this tab signs in with, if it names one itself.
    pub fn own_login(&self) -> Option<&crate::ssh_logins::SshLogin> {
        self.sftp.as_ref().or(self.login.as_ref())
    }
}

impl Tab {
    /// Whether the session file keeps it. A teammate lives with its leader, a container ends with its tab, and a
    /// temporary tab belongs to a command.
    pub fn is_saved(&self) -> bool {
        self.leader.is_none() && self.container.is_none() && !self.temporary
    }

    /// The terminal shows another computer: any tab of a remote workspace (`in_remote`), or a tab on a
    /// saved login in any workspace. What it reports, such as its folder, names paths there, not here.
    pub fn shows_server(&self, in_remote: bool) -> bool {
        in_remote || self.ssh.is_some()
    }

    /// The lead of the agent team this terminal is a teammate in. A pop-up over a page has a `leader` too.
    pub fn team_lead(&self) -> Option<usize> {
        self.leader.filter(|_| self.kind == TabKind::Shell)
    }

    /// 다음에 만들 탭의 id. 이보다 작은 id는 모두 이미 만든 탭이다.
    pub fn next_id() -> usize {
        NEXT_TAB_ID.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// 저장 세션의 탭 id를 다시 쓸 수 있게 다음 id를 그 뒤로 미룬다.
    pub fn reserve_ids(past: usize) {
        NEXT_TAB_ID.fetch_max(past + 1, std::sync::atomic::Ordering::Relaxed);
    }

    /// 지금 연 파일에서 원격 이미지를 불러와도 되는지.
    pub fn remote_images_allowed(&self) -> bool {
        self.remote_images.is_some() && self.remote_images == self.file
    }

    pub fn new(kind: TabKind, cwd: PathBuf) -> Self {
        Self {
            id: NEXT_TAB_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            key: crate::ipc::token()[..16].to_owned(),
            kind,
            cwd,
            title: None,
            startup: None,
            url: None,
            drawings: Vec::new(),
            terminal: None,
            browser: None,
            browser_session: None,
            graph: None,
            repo: None,
            file: None,
            editor: None,
            media: None,
            files: None,
            dirty: false,
            preview: false,
            markdown_view: false,
            remote_images: None,
            modified: None,
            busy: false,
            attach: None,
            replay: Vec::new(),
            recovered: None,
            unchecked: false,
            file_notice: None,
            notice_details: false,
            cursor: None,
            pty: None,
            size: None,
            leader: None,
            opener: None,
            is_popup: false,
            spawned_by: None,
            grants: Vec::new(),
            input_key: crate::ipc::token(),
            agents: Vec::new(),
            used: Use::default(),
            run: None,
            env: Vec::new(),
            container: None,
            temporary: false,
            ssh: None,
            sub: None,
            placed: false,
        }
    }
}

/// 터미널 앞에서 도는 프로그램의 탭 이름. 표에 있는 프로그램이면 `(이름, true)`,
/// 없으면 `(실행 파일 이름, false)`, 셸이면 None. 다른 프로그램을 실행해 알아내지 않는다.
/// 인자 0을 먼저 본다. Claude Code 네이티브 설치본은 실행 파일 이름이 버전(`2.1.3`)이라서다.
pub fn program_title(name: &str, argv: &[String]) -> Option<(String, bool)> {
    if let Some(agent) = crate::agent_cli::detect(name, argv) {
        return Some((agent.label.to_owned(), true));
    }
    // node는 process.title로 인자 0을 "npm run dev"처럼 통째로 바꾸기도 한다.
    // 인자는 앞 16개만 본다. 실행기를 겹겹이 쌓은 인자(`node node node …`)도 이 안에서 끝난다.
    let words: Vec<&str> = match argv {
        [] => vec![name],
        [one] if one.contains(' ') => one.split_whitespace().take(16).collect(),
        _ => argv.iter().take(16).map(String::as_str).collect(),
    };
    if let Some(known) = known_program(&words) {
        return Some((known, true));
    }
    let first = base(words.first()?);
    if !is_shell_name(&first.to_ascii_lowercase()) {
        return Some((first, false));
    }
    // 셸이 돌리는 스크립트(`bash deploy.sh`)는 스크립트 이름. `-c`로 넘긴 명령은 셸 그대로 둔다.
    let script = words[1..].iter().find(|w| !w.starts_with('-'))?;
    (!words.contains(&"-c")).then(|| (base(script), false))
}

/// 터미널 앞 프로그램을 다시 켠 뒤 같은 탭에서 다시 돌릴 명령. 셸에 그대로 넣을 수 있게 인용한다.
/// 스크립트를 실행한 인터프리터(`node /opt/homebrew/bin/npm run dev`)는 PATH의 이름(`npm run dev`)으로 되돌린다.
/// `on_path`는 이름을 PATH에서 찾는다. 제어 문자가 든 인자는 받지 않는다.
pub fn rerun_command(argv: &[String], on_path: impl Fn(&str) -> Option<PathBuf>) -> Option<String> {
    let mut words: Vec<String> = match argv {
        [] => return None,
        // node가 process.title로 인자 0을 통째로 바꾼 꼴.
        [one] if one.contains(' ') => one.split_whitespace().map(str::to_owned).collect(),
        _ => argv.to_vec(),
    };
    if words.iter().any(|w| w.chars().any(char::is_control)) {
        return None;
    }
    let same = |a: &Path, b: &Path| {
        dunce::canonicalize(a).unwrap_or(a.into()) == dunce::canonicalize(b).unwrap_or(b.into())
    };
    let on_path_as = |word: &str| {
        let name = base(word);
        let found = on_path(&name)?;
        (Path::new(word).is_absolute() && same(&found, Path::new(word))).then_some(name)
    };
    let interpreter = matches!(
        base(&words[0]).as_str(),
        "node" | "python" | "python3" | "ruby" | "perl" | "bun"
    );
    if interpreter && let Some(name) = words.get(1).and_then(|w| on_path_as(w)) {
        words.remove(0);
        words[0] = name;
    } else if let Some(name) = on_path_as(&words[0]) {
        words[0] = name;
    }
    let quote = |w: &String| {
        let plain = !w.is_empty()
            && w.chars()
                .all(|c| c.is_ascii_alphanumeric() || "_./:=@%+,-".contains(c));
        if plain {
            w.clone()
        } else {
            format!("'{}'", w.replace('\'', r"'\''"))
        }
    };
    let command = words.iter().map(quote).collect::<Vec<_>>().join(" ");
    (command.len() <= 1000).then_some(command)
}

/// 경로를 뗀 이름. 로그인 셸의 `-zsh`도 `zsh`로.
fn base(word: &str) -> String {
    word.rsplit('/')
        .next()
        .unwrap_or(word)
        .trim_start_matches('-')
        .to_owned()
}

pub fn is_shell_name(name: &str) -> bool {
    matches!(
        name,
        "zsh" | "bash" | "fish" | "sh" | "dash" | "nu" | "login"
    )
}

fn known_program(words: &[&str]) -> Option<String> {
    let first = base(words.first()?);
    let lower = first.to_ascii_lowercase();
    // 인자에서 플래그를 뺀 처음 두 낱말을 붙인 짧은 꼴: `npm run dev`, `cargo run`.
    let short = |head: &str, rest: &[&str]| {
        std::iter::once(head.to_owned())
            .chain(
                rest.iter()
                    .filter(|w| !w.starts_with('-'))
                    .take(2)
                    .map(|w| base(w)),
            )
            .collect::<Vec<_>>()
            .join(" ")
    };
    if let Some(agent) = crate::sessions::agent_of_word(words.first()?) {
        return Some(agent.label().to_owned());
    }
    Some(match lower.as_str() {
        "vim" | "vi" => "Vim".into(),
        "nvim" => "Neovim".into(),
        "ssh" | "mosh" => {
            // 값을 받는 옵션(`-p 22`)의 값은 호스트가 아니다.
            let mut rest = words[1..].iter();
            let mut host = None;
            while let Some(w) = rest.next() {
                if matches!(
                    *w,
                    "-p" | "-i" | "-l" | "-o" | "-F" | "-J" | "-L" | "-R" | "-D"
                ) {
                    rest.next();
                } else if !w.starts_with('-') {
                    host = Some(*w);
                    break;
                }
            }
            host.map_or_else(|| first.clone(), |h| format!("{first} {h}"))
        }
        "npm" | "pnpm" | "yarn" | "npx" | "pnpx" | "bunx" | "cargo" | "go" | "make" | "just"
        | "uv" | "uvx" | "poetry" => short(&first, &words[1..]),
        // 스크립트를 돌리는 실행기. 스크립트가 표에 있으면 그 이름(`node .../claude` → Claude Code),
        // 없으면 `python manage.py runserver` 꼴. 셸 스크립트(`sh .../claude`)는 표에 있을 때만.
        w if matches!(w, "node" | "nodejs" | "bun" | "deno" | "ruby" | "perl")
            || w.starts_with("python")
            || is_shell_name(w) =>
        {
            let shell = is_shell_name(w);
            let at = words[1..].iter().position(|w| !w.starts_with('-'))? + 1;
            let script = words[at];
            if script.contains("claude-code") {
                return Some("Claude Code".into());
            }
            let stem = base(script);
            let stem = [".js", ".mjs", ".cjs", ".ts", ".py"]
                .iter()
                .find_map(|ext| stem.strip_suffix(ext))
                .unwrap_or(&stem);
            let mut inner = vec![stem];
            inner.extend_from_slice(&words[at + 1..]);
            let known = known_program(&inner);
            if shell {
                return known;
            }
            known.unwrap_or_else(|| short(&first, &words[1..]))
        }
        _ => return None,
    })
}

/// 프로그램이 OSC 0/2로 정한 제목 가운데 탭 이름으로 쓸 만한 것. 셸이 프롬프트마다 넣는 경로
/// (Ghostty 셸 통합은 `~/dev/x`나 줄인 `…/a/b/c`)는 뺀다.
pub fn osc_title(title: &str) -> Option<&str> {
    let title = title.trim();
    (!title.is_empty() && !title.starts_with(['/', '~', '…']) && !title.starts_with("..."))
        .then_some(title)
}

/// 파일의 수정 시각. 못 읽으면 None.
pub fn modified_time(path: &Path) -> Option<std::time::SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The biggest file an editor tab edits. Measured in a debug build: a 20 MB file opens and draws
/// in about 1.2 s and takes about 60 ms per typed key with its frame.
pub const MAX_EDIT_BYTES: u64 = 20 * 1024 * 1024;

/// The biggest file an editor tab shows, read-only above `MAX_EDIT_BYTES` (50 MB: about 3 s to
/// open and draw in a debug build).
pub const MAX_VIEW_BYTES: u64 = 50 * 1024 * 1024;

/// What a file error means for the user, in a few words.
pub fn io_reason(e: &std::io::Error) -> String {
    use std::io::ErrorKind as K;
    let key = match e.kind() {
        K::NotFound => "ws.io.not_found",
        K::PermissionDenied => "ws.io.permission",
        K::StorageFull | K::QuotaExceeded => "ws.io.disk_full",
        K::ReadOnlyFilesystem => "ws.io.read_only",
        K::IsADirectory => "ws.io.is_dir",
        K::FileTooLarge => "ws.io.too_large",
        _ => return tr_args("ws.io.other", &[("error", e)]),
    };
    tr(key).to_owned()
}

/// 편집 탭에 띄울 글을 읽는다. 너무 크거나 글자가 아닌 파일은 열지 않는다.
/// A remote file is read over ssh, so call this off the UI thread for those.
pub fn read_text(path: &Path) -> Result<String, String> {
    if crate::remote::locate(path).is_some() {
        return crate::remote_fs::read_text(path).map(|(text, _)| text);
    }
    let size = fs::metadata(path)
        .map_err(|e| tr_args("ws.file.read_failed", &[("error", &io_reason(&e))]))?
        .len();
    check_size(size)?;
    let bytes =
        fs::read(path).map_err(|e| tr_args("ws.file.read_failed", &[("error", &io_reason(&e))]))?;
    decode_text(bytes)
}

pub fn check_size(size: u64) -> Result<(), String> {
    if size > MAX_VIEW_BYTES {
        return Err(tr_args(
            "ws.file.too_large",
            &[
                ("size", &format!("{:.1}", size as f64 / 1024. / 1024.)),
                ("max", &(MAX_VIEW_BYTES / 1024 / 1024).to_string()),
            ],
        ));
    }
    Ok(())
}

/// The text of a file's bytes, or why the editor will not open it.
pub fn decode_text(bytes: Vec<u8>) -> Result<String, String> {
    if bytes.contains(&0) {
        return Err(tr("ws.file.not_text").into());
    }
    String::from_utf8(bytes).map_err(|_| tr("ws.file.not_utf8").into())
}

pub struct Workspace {
    pub name: String,
    pub root: PathBuf,
    pub tabs: Vec<Tab>,
    /// Sub-workspaces, in sidebar order.
    pub subs: Vec<Sub>,
    pub open: bool,
    pub expanded: HashSet<PathBuf>,
    /// 소스 제어 패널이 보일 저장소들. 백그라운드에서 읽어 채운다.
    pub repos: Vec<Repo>,
    /// 저장소 상태를 다시 읽어야 하는지. 화면을 그릴 때 보고 뒤에서 읽는다.
    pub repos_stale: bool,
    /// 저장소 상태를 읽는 중인지. 겹쳐 돌리지 않는다.
    pub repos_busy: bool,
    /// 파일 목록이 칠할 Git 상태. 백그라운드에서 읽어 채운다.
    pub marks: FileMarks,
    /// 상태를 읽는 중인지. 겹쳐 돌리지 않는다.
    pub marks_busy: bool,
    /// `.cozzle/settings.json`이 사용자 설정을 덮어쓰는 값.
    pub settings: crate::settings::Overlay,
    /// Where the Settings screen saves edits while this project is open. Starts at all projects.
    pub save_target: crate::settings::SaveTarget,
    /// 이 폴더가 git worktree면 그 원래 저장소. 사이드바에서 원래 저장소 아래에 묶어 보인다.
    pub worktree_of: Option<PathBuf>,
    /// worktree의 (브랜치, 커밋 안 한 변경 수). 뒤에서 읽어 채운다.
    pub worktree: Option<(String, usize)>,
    /// Whether other worktrees of its fan-out were there at the last look.
    pub has_siblings: bool,
    /// 가운데 영역의 칸 트리. 탭 목록(`tabs`)은 늘 이 트리를 읽는 순서로 맞춘다.
    pub layout: crate::pane_tree::Layout,
    /// Set for an SSH remote workspace: its terminals run on that host and `root` is a placeholder.
    pub remote: Option<crate::remote::Target>,
    /// Why the last remote terminal ended, shown with Retry.
    pub remote_error: Option<String>,
    /// A remote workspace's file list, read from the server in the background.
    pub remote_files: RemoteFiles,
}

#[derive(Default)]
pub struct RemoteFiles {
    /// What each read folder holds.
    pub dirs: HashMap<PathBuf, crate::remote_fs::Entries>,
    pub busy: bool,
    /// Asked again while busy (a folder opened): read once more when the current read ends.
    pub again: bool,
    /// Why the last read failed, shown with Retry.
    pub error: Option<String>,
    /// When the panels last read the server on their own timer; they poll it less often.
    pub polled: Option<std::time::Instant>,
    /// The saved login it needs was locked at the last look.
    pub locked: bool,
}

impl Workspace {
    pub fn open(root: PathBuf) -> Self {
        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.to_string_lossy().into_owned());
        let settings = crate::settings::Overlay::load(&root);
        let worktree_of = crate::worktree::origin_of(&root);
        Self {
            name,
            tabs: vec![Tab::new(TabKind::Shell, root.clone())],
            subs: Vec::new(),
            root,
            open: true,
            expanded: HashSet::new(),
            repos: Vec::new(),
            repos_stale: true,
            repos_busy: false,
            marks: FileMarks::default(),
            marks_busy: false,
            settings,
            save_target: Default::default(),
            worktree_of,
            worktree: None,
            has_siblings: false,
            layout: Default::default(),
            remote: None,
            remote_error: None,
            remote_files: RemoteFiles::default(),
        }
    }

    /// A remote workspace. None when there is no private runtime folder for its placeholder root.
    pub fn open_remote(target: crate::remote::Target) -> Option<Self> {
        let mut ws = Self::open(target.root()?);
        ws.name = target.name();
        ws.remote = Some(target);
        Some(ws)
    }

    pub fn toggle_dir(&mut self, path: &Path) {
        if !self.expanded.remove(path) {
            self.expanded.insert(path.to_path_buf());
        }
    }

    pub fn file_rows(&self) -> Vec<FileRow> {
        let mut rows = Vec::new();
        if self.remote.is_some() {
            let list = |dir: &Path| -> Vec<(String, PathBuf, bool)> {
                let entries = self.remote_files.dirs.get(dir);
                entries
                    .into_iter()
                    .flatten()
                    .map(|(name, is_dir)| (name.clone(), dir.join(name), *is_dir))
                    .collect()
            };
            push_dir(&self.root, 0, &self.expanded, &mut rows, &list);
        } else {
            push_dir(&self.root, 0, &self.expanded, &mut rows, &read_dir_entries);
        }
        rows
    }

    /// Folders a remote file list reads: the root and every open folder inside it.
    pub fn remote_dirs(&self) -> Vec<PathBuf> {
        let mut open: Vec<PathBuf> = self
            .expanded
            .iter()
            .filter(|d| d.starts_with(&self.root))
            .cloned()
            .collect();
        open.sort();
        let mut dirs = vec![self.root.clone()];
        dirs.extend(open);
        dirs
    }
}

pub struct FileRow {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
}

type Lister<'a> = &'a dyn Fn(&Path) -> Vec<(String, PathBuf, bool)>;

fn read_dir_entries(dir: &Path) -> Vec<(String, PathBuf, bool)> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    read.flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".git" || name == ".DS_Store" {
                return None;
            }
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            Some((name, entry.path(), is_dir))
        })
        .collect()
}

fn push_dir(
    dir: &Path,
    depth: usize,
    expanded: &HashSet<PathBuf>,
    rows: &mut Vec<FileRow>,
    list: Lister,
) {
    let mut entries = list(dir);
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
            push_dir(&path, depth + 1, expanded, rows, list);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub path: String,
    pub code: char,
    /// 커밋할 목록(인덱스) 쪽 상태 글자. `git status --porcelain`의 첫 칸.
    pub staged: char,
    /// 작업 트리 쪽 상태 글자. 둘째 칸. 새 파일은 둘 다 `?`.
    pub unstaged: char,
    /// 이름을 바꿨거나 복사한 파일의 원래 경로.
    pub orig: Option<String>,
}

impl Change {
    /// 병합 충돌로 손봐야 하는 파일인지(`UU`·`AA`·`DU` 등).
    pub fn conflict(&self) -> bool {
        matches!(
            (self.staged, self.unstaged),
            ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D')
        )
    }

    /// 커밋할 목록에 올라간 변경이 있는지.
    pub fn in_index(&self) -> bool {
        !self.conflict() && !matches!(self.staged, ' ' | '?' | '!')
    }

    /// 아직 올리지 않은 작업 트리 변경(새 파일 포함)이 있는지.
    pub fn in_tree(&self) -> bool {
        !self.conflict() && (self.unstaged != ' ' || self.staged == '?')
    }

    /// git에 넘길 경로들. 이름을 바꾼 파일은 원래 경로도 넣어야 양쪽이 함께 움직인다.
    pub fn paths(&self) -> Vec<String> {
        self.orig
            .iter()
            .cloned()
            .chain(std::iter::once(self.path.clone()))
            .collect()
    }

    /// The status as a fixed word for the CLI's JSON, the same in every language, and the locale key
    /// of the name that the user reads.
    pub fn status(&self) -> (&'static str, &'static str) {
        match self.code {
            _ if self.conflict() => ("conflict", "files.status.conflict"),
            'A' | 'C' => ("added", "files.status.added"),
            'D' => ("deleted", "files.status.deleted"),
            'R' => ("renamed", "files.status.renamed"),
            '?' => ("untracked", "files.status.untracked"),
            _ => ("modified", "files.status.modified"),
        }
    }

    /// The status in the user's language.
    pub fn label(&self) -> &'static str {
        tr(self.status().1)
    }
}

/// `git -C dir`. In a remote workspace the same arguments run the server's git through
/// `cozzle-cli remote-git`, which maps `dir` to the remote folder, so callers stay the same.
/// With remote folders turned off by policy, git runs on the empty placeholder and finds nothing.
pub fn git_at(dir: &Path) -> Command {
    let target = crate::remote::locate(dir)
        .filter(|_| crate::policy::current().remote_workspaces());
    if let (Some(target), Some(cli)) = (target, crate::git_ops::cli_path()) {
        let mut command = crate::background::command(cli);
        command.args(["remote-git", &target.destination()]);
        command.arg("-C").arg(dir);
        match crate::ssh_auth::ride(&target) {
            Ok(Some(ssh)) => {
                command.env(crate::remote::RIDE, crate::remote::ride_json(&ssh.program, &ssh.args, &ssh.env));
                // Its ssh starts where it does. `-C` names the folder on the server.
                if let Some(dir) = ssh.cwd {
                    command.current_dir(dir);
                }
            }
            Ok(None) => {}
            // The CLI shows it as its error instead of connecting.
            Err(reason) => {
                command.env(crate::remote::RIDE, reason);
            }
        }
        return command;
    }
    let mut command = crate::background::command("git");
    command.arg("-C").arg(dir);
    command
}

/// Read-only git for calls the user did not ask for. It runs no program that the repository's config named
/// when it was read here, and fetches nothing, missing objects included. Commits, pushes and checkouts the
/// user starts do not use this, because their hooks have to run.
///
/// Git has no switch to leave out the repository's config, so each setting that can name a program is set
/// here, where it wins over every config file. When the names cannot be read, the command fails. Git inside
/// a submodule does not get these settings: give `--ignore-submodules=dirty` to what compares the work tree.
///
/// Full protection needs git 2.45.
pub fn quiet_git(dir: &Path) -> Command {
    let mut command = git_in_repo(dir);
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        // No transport at all. Unlike `protocol.allow`, no config can add one.
        .env("GIT_ALLOW_PROTOCOL", "")
        // 저장소의 .gitattributes 대신 빈 트리에서 속성을 읽게 해, 저장소가 정한 filter·textconv
        // 명령(filter.<이름>.clean 등)이 뒤에서 돌지 않게 한다.
        .env("GIT_ATTR_SOURCE", "4b825dc642cb6eb9a060e54bf8d69288fbee4904");
    const FIXED: &[&str] = &[
        "core.fsmonitor=false",
        "core.hooksPath=/dev/null",
        "diff.external=",
        "core.pager=cat",
        "core.untrackedCache=false",
        "core.sshCommand=",
        "core.askPass=",
        "credential.helper=",
        "core.gitProxy=",
        "protocol.allow=never",
        // Signature checks run gpg/ssh programs named by the repository config.
        "log.showSignature=false",
        // Nothing run through here is a commit the user asked for (those use plain git and keep
        // signing), so never sign either.
        "commit.gpgSign=false",
        "tag.gpgSign=false",
        "gpg.program=",
        "gpg.openpgp.program=",
        "gpg.x509.program=",
        "gpg.ssh.program=",
        "core.alternateRefsCommand=",
        // Git inside a submodule reads the submodule's own config, without any of these settings.
        "diff.submodule=short",
        "status.submoduleSummary=false",
        "submodule.recurse=false",
        // Housekeeping after a fetch can run `gc.recentObjectsHook`.
        "gc.auto=0",
        "maintenance.auto=false",
        // Print non-ASCII paths as-is so callers can show and open them.
        "core.quotePath=false",
    ];
    for pair in FIXED {
        command.args(["-c", pair]);
    }
    let Some(programs) = config_programs(dir) else {
        // Not a setting, so git stops with this text.
        command.args(["-c", "cozzle could not read which programs the repository config names"]);
        return command;
    };
    for (kind, name) in programs {
        let keys: &[&str] = match kind.as_str() {
            "filter" => &["clean=", "smudge=", "process=", "required=false"],
            // `core.hooksPath` does not cover hooks that are set in the config.
            "hook" => &["enabled=false"],
            _ => &["textconv=", "command="],
        };
        for key in keys {
            command.arg("-c").arg(format!("{kind}.{name}.{key}"));
        }
    }
    command
}

/// Git that takes no folder among the files of a repository for a repository of its own.
fn git_in_repo(dir: &Path) -> Command {
    let mut command = git_at(dir);
    if in_outer_repo(dir) {
        command.args(["-c", "safe.bareRepository=explicit"]);
    }
    command
}

/// Whether `dir` lies in the files of a repository. A folder there that only looks like a bare repository is
/// content of it, and its config must not be read. A bare repository of its own, or the one that `.git`
/// points to, still works, but not a folder in a worktree that was put into that repository's git folder. On a
/// server this cannot be seen, so it counts as one that does.
fn in_outer_repo(dir: &Path) -> bool {
    if crate::remote::locate(dir).is_some() {
        return true;
    }
    let real = dunce::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let Some(dot_git) = dot_git(&real) else { return false };
    let Some((git_dir, common)) = git_dirs(&dot_git) else { return true };
    let top = dot_git.parent().unwrap_or(&dot_git);
    let is_opened = |d: PathBuf| real.starts_with(&d) && !top.starts_with(&d);
    ![git_dir, common].iter().any(|d| dunce::canonicalize(d).is_ok_and(is_opened))
}

/// The nearest `.git` from `dir` up.
fn dot_git(dir: &Path) -> Option<PathBuf> {
    dir.ancestors().map(|d| d.join(".git")).find(|p| p.exists())
}

/// The git folder behind a `.git` folder or file, and the one it shares with other worktrees.
fn git_dirs(dot_git: &Path) -> Option<(PathBuf, PathBuf)> {
    let git_dir = if dot_git.is_file() {
        let text = fs::read_to_string(dot_git).ok()?;
        let target = text.lines().next()?.strip_prefix("gitdir:")?.trim().to_owned();
        dot_git.parent()?.join(target)
    } else {
        dot_git.to_path_buf()
    };
    let common = match fs::read_to_string(git_dir.join("commondir")) {
        Ok(rel) => git_dir.join(rel.trim()),
        Err(_) => git_dir.clone(),
    };
    Some((git_dir, common))
}

/// The root of the main checkout of the repository that holds `dir`, also from a linked worktree.
pub fn main_checkout(dir: &Path) -> Option<PathBuf> {
    let (_, common) = git_dirs(&dot_git(dir)?)?;
    dunce::canonicalize(common).ok()?.parent().map(Path::to_path_buf)
}

/// Config files that can name a program for `dir`, with what they hold: a time and a size can stay the same
/// over a change. None when the repository config cannot be followed (includes, no `.git`), so the caller
/// reads afresh.
type Stamp = Vec<(PathBuf, Option<Vec<u8>>)>;

fn config_stamp(dir: &Path) -> Option<Stamp> {
    // Git looks up from the real folder.
    let dir = dunce::canonicalize(dir).ok()?;
    let dot_git = dot_git(&dir)?;
    // Git before 2.38 takes a folder that looks like a bare repository for one, with a config of its own.
    if dir.ancestors().take_while(|d| Some(*d) != dot_git.parent()).any(|d| d.join("HEAD").exists()) {
        return None;
    }
    let (git_dir, common) = git_dirs(&dot_git)?;
    let mut stamp = Stamp::new();
    for file in [common.join("config"), git_dir.join("config.worktree")] {
        let text = fs::read(&file).ok();
        if text.as_ref().is_some_and(|t| t.to_ascii_lowercase().windows(7).any(|w| w == b"include")) {
            return None;
        }
        stamp.push((file, text));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|h| h.join(".config")));
    let own = [home.map(|h| h.join(".gitconfig")), xdg.map(|x| x.join("git/config")), Some("/etc/gitconfig".into())];
    stamp.extend(own.into_iter().flatten().map(|file| {
        let text = fs::read(&file).ok();
        (file, text)
    }));
    Some(stamp)
}

/// Filter and diff drivers and hooks that the config for `dir` names, as (`filter`|`diff`|`hook`, name).
type Programs = Vec<(String, String)>;

/// `Programs`, cached until a config file changes, so each background git call does not spawn a second
/// `git config`. None when they could not be read.
fn config_programs(dir: &Path) -> Option<Programs> {
    if crate::remote::locate(dir).is_some() {
        return remote_programs(dir);
    }
    type Cache = HashMap<PathBuf, (Stamp, Programs)>;
    static CACHE: std::sync::LazyLock<std::sync::Mutex<Cache>> =
        std::sync::LazyLock::new(Default::default);
    // Stamp before reading: a change in between leaves a stale stamp, which only forces a re-read.
    let stamp = config_stamp(dir);
    if let Some(stamp) = &stamp {
        let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((seen, names)) = cache.get(dir)
            && seen == stamp
        {
            return Some(names.clone());
        }
    }
    let names = read_programs(dir)?;
    if let Some(stamp) = stamp {
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= 256 {
            cache.clear();
        }
        cache.insert(dir.to_path_buf(), (stamp, names.clone()));
    }
    Some(names)
}

/// `config_programs` on a server: its config files cannot be stamped from here, so the names are read
/// again after a short while instead of costing a second round trip on every call.
fn remote_programs(dir: &Path) -> Option<Programs> {
    type Cache = HashMap<PathBuf, (std::time::Instant, Programs)>;
    static CACHE: std::sync::LazyLock<std::sync::Mutex<Cache>> =
        std::sync::LazyLock::new(Default::default);
    const FRESH: std::time::Duration = std::time::Duration::from_secs(30);
    if let Some((read, names)) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).get(dir)
        && read.elapsed() < FRESH
    {
        return Some(names.clone());
    }
    let names = read_programs(dir)?;
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= 256 {
        cache.clear();
    }
    cache.insert(dir.to_path_buf(), (std::time::Instant::now(), names.clone()));
    Some(names)
}

/// Asks git, which follows includes, but reads no config among the repository's files. Reading runs nothing. The whole list is read, because a pattern
/// given to git does not match names that are no text in the user's language setting.
fn read_programs(dir: &Path) -> Option<Programs> {
    let output = git_in_repo(dir)
        .args(["config", "-z", "--name-only", "--list"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .ok()?;
    if output.status.success() { parse_programs(&output.stdout) } else { None }
}

/// Parses `git config -z --name-only` output: NUL-separated keys such as `filter.a=b.clean`. The name may be
/// empty. None when one cannot be given to `-c`: it is no UTF-8, or holds `=`, where `-c` ends the key.
fn parse_programs(out: &[u8]) -> Option<Programs> {
    let is_program = |key: &&[u8]| {
        let name = key.rsplit(|b| *b == b'.').next().unwrap_or_default();
        key.starts_with(b"filter.") && matches!(name, b"clean" | b"smudge" | b"process")
            || key.starts_with(b"diff.") && matches!(name, b"textconv" | b"command")
            || key.starts_with(b"hook.") && matches!(name, b"command" | b"event")
    };
    let mut names = Programs::new();
    for key in out.split(|b| *b == 0).filter(is_program) {
        let key = std::str::from_utf8(key).ok()?;
        // Without a second dot it is a plain setting such as `diff.command`.
        if let Some((kind, rest)) = key.split_once('.')
            && let Some((name, _)) = rest.rsplit_once('.')
        {
            if name.contains('=') {
                return None;
            }
            names.push((kind.to_owned(), name.to_owned()));
        }
    }
    names.sort();
    names.dedup();
    Some(names)
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let output = quiet_git(dir).args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// 테스트가 저장소를 꾸밀 때 쓰는 보통 git.
#[cfg(test)]
fn git_result(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new("git");
    command.arg("-C").arg(dir).args(args);
    run(command)
}

fn run(mut command: Command) -> Result<String, String> {
    let output = command
        .output()
        .map_err(|e| tr_args("ws.git.run_failed", &[("error", &e)]))?;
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
    let mut command = quiet_git(root);
    command.args(["grep", "-z", "-n", "-I", "-i", "-F", "--untracked", "-e", query]);
    match run(command) {
        Ok(out) => Ok(parse_hits(&out)),
        // git grep은 찾은 게 없으면 메시지 없이 실패한다.
        Err(message) if message.is_empty() => Ok(Vec::new()),
        Err(message) => Err(message),
    }
}

/// `git grep -z -n` lines: `path\0line\0text\n`. NUL keeps `:` and newlines in paths apart from the fields.
fn parse_hits(out: &str) -> Vec<Hit> {
    let mut hits = Vec::new();
    let mut rest = out;
    while hits.len() < MAX_HITS {
        let Some((path, after)) = rest.split_once('\0') else {
            break;
        };
        let Some((line, after)) = after.split_once('\0') else {
            break;
        };
        let (text, after) = after.split_once('\n').unwrap_or((after, ""));
        rest = after;
        if let Ok(line) = line.parse() {
            hits.push(Hit {
                path: path.to_owned(),
                line,
                text: text.trim().chars().take(200).collect(),
            });
        }
    }
    hits
}

/// `git status --porcelain=v1 -z`의 항목들. 이름을 바꾼 항목은 다음 칸에 원래 경로가 온다.
fn parse_status(out: &str) -> Vec<Change> {
    let mut changes = Vec::new();
    let mut fields = out.split('\0');
    while let Some(entry) = fields.next() {
        if entry.len() < 4 || !entry.is_char_boundary(3) {
            continue;
        }
        let mut codes = entry.chars();
        let staged = codes.next().unwrap_or(' ');
        let unstaged = codes.next().unwrap_or(' ');
        let orig = (matches!(staged, 'R' | 'C') || matches!(unstaged, 'R' | 'C'))
            .then(|| fields.next().map(str::to_owned))
            .flatten();
        let code = if staged == '?' {
            '?'
        } else if staged != ' ' {
            staged
        } else {
            unstaged
        };
        changes.push(Change {
            path: entry[3..].to_string(),
            code,
            staged,
            unstaged,
            orig,
        });
    }
    changes
}

/// 파일 목록에 칠할 Git 상태. 경로는 모두 절대 경로다.
#[derive(Default)]
pub struct FileMarks {
    /// 바뀐 파일(또는 통째로 새 폴더)과 상태 글자. M 수정, A 추가, U 새 파일, C 충돌, D 삭제, R 이름 바꿈.
    status: HashMap<PathBuf, char>,
    /// 안에 바뀐 파일이 있는 폴더와 그중 가장 눈에 띄어야 할 상태 글자.
    dirs: HashMap<PathBuf, char>,
    /// Git이 무시하는 파일·폴더. 폴더면 그 안도 모두 무시된다.
    ignored: HashSet<PathBuf>,
}

impl FileMarks {
    /// 파일·폴더 자신의 상태. 새 폴더 안의 항목도 새 파일이다.
    pub fn status(&self, path: &Path) -> Option<char> {
        path.ancestors().find_map(|p| {
            self.status
                .get(p)
                .copied()
                .filter(|code| p == path || *code == 'U')
        })
    }

    /// 안에 바뀐 파일이 있는 폴더면 그 상태.
    pub fn dir_status(&self, dir: &Path) -> Option<char> {
        self.dirs.get(dir).copied()
    }

    /// 무시된 폴더 안의 항목도 무시된 것으로 본다.
    pub fn is_ignored(&self, path: &Path) -> bool {
        path.ancestors().any(|p| self.ignored.contains(p))
    }

    /// 파일 목록 한 줄에 붙일 표시: (상태 글자, 폴더 점인지). 파일은 글자, 바뀐 것이 든 폴더는 점이다.
    /// 무시된 항목은 무시가 시작된 줄에만 `I`를 붙인다(그 안은 흐리게만 보인다).
    pub fn row_mark(&self, path: &Path, is_dir: bool) -> Option<(char, bool)> {
        let own = self
            .status(path)
            .or_else(|| self.ignored.contains(path).then_some('I'));
        match (own, is_dir) {
            (Some('I'), _) => Some(('I', false)),
            (Some(code), false) => Some((code, false)),
            (own, true) => own.or_else(|| self.dir_status(path)).map(|c| (c, true)),
            (None, false) => None,
        }
    }
}

/// 폴더에 올릴 상태를 고를 때 무엇이 앞서는지.
fn rank(code: char) -> u8 {
    match code {
        'C' => 3,
        'M' | 'D' => 2,
        _ => 1,
    }
}

/// 파일 목록에 칠할 상태. 폴더가 저장소가 아니면 하위 저장소들의 상태를 합친다.
/// 큰 저장소에선 느릴 수 있어 백그라운드에서 부른다.
pub fn file_marks(root: &Path) -> FileMarks {
    let mut marks = FileMarks::default();
    for repo in find_repos(root) {
        let one = repo_marks(&repo);
        marks.status.extend(one.status);
        marks.dirs.extend(one.dirs);
        marks.ignored.extend(one.ignored);
    }
    marks
}

/// 하위 .gitignore·.git/info/exclude·전역 excludes를 모두 반영한 상태를 한 번에 읽는다.
/// Git 저장소가 아니면 비어 있다.
fn repo_marks(root: &Path) -> FileMarks {
    in_turn(root, || read_marks(root))
}

fn read_marks(root: &Path) -> FileMarks {
    // 저장소 맨 위를 워크스페이스 경로와 같은 표기로 구한다. 목록의 경로와 그대로 맞춰 보려는 것이다.
    let Some(prefix) = git(root, &["rev-parse", "--show-prefix"]) else {
        return FileMarks::default();
    };
    let depth = Path::new(prefix.trim_end()).components().count();
    let Some(top) = root.ancestors().nth(depth) else {
        return FileMarks::default();
    };
    // 백그라운드에서 돌므로 사용자의 git 명령과 index.lock을 다투지 않게 한다.
    let Some(out) = git(
        root,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            // Plain `--ignored` walks through every file in ignored folders such as node_modules.
            "--ignored=matching",
            "--untracked-files=normal",
            "--ignore-submodules=dirty",
        ],
    ) else {
        return FileMarks::default();
    };
    let mut marks = parse_marks(top, &out);
    let own: Vec<PathBuf> = marks.ignored.iter().filter_map(|path| ignores_itself(path, top)).collect();
    marks.ignored.extend(own);
    marks
}

/// The folder whose own `.gitignore` at `path` leaves out all of it, as tools write into their caches. Git then lists
/// what is in the folder, not the folder.
fn ignores_itself(path: &Path, top: &Path) -> Option<PathBuf> {
    let dir = path.parent().filter(|dir| path.ends_with(".gitignore") && *dir != top)?;
    let rules = fs::read_to_string(path).ok()?;
    let is_all = rules.lines().any(|rule| rule.trim() == "*") && !rules.lines().any(|rule| rule.starts_with('!'));
    is_all.then(|| dir.to_path_buf())
}

/// Folders where a change can change the Git status of `root`: `root` itself first, then the repository's Git folder
/// when it is elsewhere (a worktree, or a workspace inside a repository). Real paths. Empty for a remote workspace.
pub fn watch_dirs(root: &Path) -> Vec<PathBuf> {
    let Ok(real) = dunce::canonicalize(root) else { return Vec::new() };
    let git_dir = dot_git(root).and_then(|dot_git| git_dirs(&dot_git)).and_then(|(_, common)| dunce::canonicalize(common).ok());
    let outside = git_dir.filter(|dir| !dir.starts_with(&real));
    std::iter::once(real).chain(outside).collect()
}

fn parse_marks(top: &Path, out: &str) -> FileMarks {
    let mut marks = FileMarks::default();
    let mut entries = out.split('\0');
    while let Some(entry) = entries.next() {
        // Like parse_status: a name right after a short code would split a character.
        if entry.len() < 4 || !entry.is_char_boundary(3) {
            continue;
        }
        let (xy, rel) = entry.split_at(3);
        let path = top.join(rel.trim_end_matches('/'));
        let code = match xy.trim_end() {
            "!!" => {
                marks.ignored.insert(path);
                continue;
            }
            "??" => 'U',
            "DD" | "AU" | "UD" | "UA" | "DU" | "AA" | "UU" => 'C',
            xy if xy.starts_with('R') || xy.starts_with('C') => {
                // 이름 바꾼(복사한) 항목은 옛 경로가 뒤따른다. 복사본은 새로 더한 파일이다.
                entries.next();
                if xy.starts_with('R') { 'R' } else { 'A' }
            }
            xy if xy.contains('A') => 'A',
            xy if xy.contains('D') => 'D',
            _ => 'M',
        };
        for dir in path.ancestors().skip(1) {
            let slot = marks.dirs.entry(dir.to_path_buf()).or_insert(code);
            if rank(code) > rank(*slot) {
                *slot = code;
            }
            if dir == top {
                break;
            }
        }
        marks.status.insert(path, code);
    }
    marks
}

/// 하위 저장소를 찾아 들어가는 깊이와 찾는 개수.
const REPO_DEPTH: usize = 3;
const MAX_REPOS: usize = 50;
/// 저장소를 찾을 때 들어가지 않는 폴더. 숨김 폴더도 건너뛴다.
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    "Pods",
    "DerivedData",
];

/// 워크스페이스 안의 저장소 하나와 그 상태.
#[derive(Clone, Debug, PartialEq)]
pub struct Repo {
    pub path: PathBuf,
    pub name: String,
    /// 워크스페이스에서 본 상대 경로. 워크스페이스 자신이거나 그 위면 ".".
    pub rel: String,
    pub branch: String,
    pub ahead: u32,
    pub behind: u32,
    /// 마지막 커밋이 얼마 전인지(`2 hours ago`). 커밋이 없으면 비어 있다.
    pub when: String,
    pub changes: Vec<Change>,
}

/// dir이 들어 있는 저장소의 맨 위. dir과 같은 표기로 돌려준다. 저장소 밖이면 None.
pub fn repo_top(dir: &Path) -> Option<PathBuf> {
    if !may_be_in_repo(dir) {
        return None;
    }
    let prefix = git(dir, &["rev-parse", "--show-prefix"])?;
    let depth = Path::new(prefix.trim_end()).components().count();
    dir.ancestors().nth(depth).map(Path::to_path_buf)
}

/// Whether git could find a repository from `dir`, judged from file names alone. The panels ask every
/// few seconds, so a folder outside any repository must not cost a git process each time, while a
/// later `git init` or clone must show up on the next look. Only a "no" is final: `.git` (a folder,
/// or a file in worktrees and submodules) or `HEAD` (a bare repository) in the folder or a parent
/// still leaves the answer to git. So do a remote folder, which is not on this disk, and `GIT_DIR`,
/// which names a repository from anywhere.
fn may_be_in_repo(dir: &Path) -> bool {
    if std::env::var_os("GIT_DIR").is_some() || crate::remote::locate(dir).is_some() {
        return true;
    }
    // Git looks up from the real folder, so a link into a repository counts.
    let real = dunce::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    real.ancestors().any(|d| {
        [".git", "HEAD"].iter().any(|name| fs::symlink_metadata(d.join(name)).is_ok())
    })
}

/// 폴더가 다룰 저장소들. 폴더가 저장소 안이면 그 저장소 하나, 아니면 하위에서 찾은 것들(경로 순).
pub fn find_repos(root: &Path) -> Vec<PathBuf> {
    if let Some(top) = repo_top(root) {
        return vec![top];
    }
    let mut found = Vec::new();
    scan_repos(root, root, 1, &mut found);
    found.sort();
    found
}

/// `.git` 폴더나 파일(워크트리·서브모듈)이 있는 폴더를 찾는다. 찾은 저장소 안으로는 더 들어가지 않는다.
/// 심볼릭 링크 폴더는 따라가지 않는다.
fn scan_repos(root: &Path, dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    if depth > REPO_DEPTH {
        return;
    }
    let Ok(read) = fs::read_dir(dir) else { return };
    let mut dirs: Vec<PathBuf> = read
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str())
        })
        .map(|e| e.path())
        .collect();
    dirs.sort();
    for sub in dirs {
        if found.len() >= MAX_REPOS {
            return;
        }
        let dot_git = sub.join(".git");
        if dot_git.exists() {
            if git_dir_inside(&dot_git, root) {
                found.push(sub);
            }
        } else {
            scan_repos(root, &sub, depth + 1, found);
        }
    }
}

/// `.git`이 진짜 폴더면 받는다. 워크트리·서브모듈의 `.git` 파일은 `gitdir:`이 워크스페이스 안을
/// 가리킬 때만 받는다. 밖을 가리키는 저장소는 우리가 모르는 설정을 끌어올 수 있다. 링크는 받지 않는다.
fn git_dir_inside(dot_git: &Path, root: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(dot_git) else {
        return false;
    };
    if meta.is_dir() {
        return true;
    }
    if !meta.is_file() {
        return false;
    }
    let Some(target) = fs::read_to_string(dot_git).ok().and_then(|text| {
        let path = text
            .lines()
            .next()?
            .strip_prefix("gitdir:")?
            .trim()
            .to_owned();
        Some(dot_git.parent()?.join(path))
    }) else {
        return false;
    };
    match (dunce::canonicalize(&target), dunce::canonicalize(root)) {
        (Ok(target), Ok(root)) => target.starts_with(root),
        _ => false,
    }
}

/// 워크스페이스에서 본 상대 경로. 같거나 바깥이면 ".".
pub fn rel_path(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rel) if !rel.as_os_str().is_empty() => slash_path(rel),
        _ => ".".into(),
    }
}

/// A relative path with `/` between its parts on every system, the way git shows paths.
pub fn slash_path(rel: &Path) -> String {
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Repositories read at once; each read spawns a few gits, and a folder may hold up to `MAX_REPOS`.
const REPO_JOBS: usize = 4;

/// 찾은 저장소마다 브랜치·앞섬/뒤짐·변경을 읽는다. `REPO_JOBS`개씩 나란히 읽어 기다림을 줄인다.
pub fn repos(root: &Path) -> Vec<Repo> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let paths = find_repos(root);
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<Repo>>> = paths.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        let workers: Vec<_> = (0..REPO_JOBS.min(paths.len()))
            .map(|_| {
                s.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(path) = paths.get(i) else { break };
                        let repo = read_repo(root, path.clone());
                        *slots[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(repo);
                    }
                })
            })
            .collect();
        // Joined here so a panicking read drops only its repositories, not the whole list.
        for worker in workers {
            let _ = worker.join();
        }
    });
    slots
        .into_iter()
        .filter_map(|slot| slot.into_inner().ok().flatten())
        .collect()
}

/// The turn to read the status of the repository at `repo`, one for every panel and workspace that shows it.
fn turn(repo: &Path) -> Arc<Mutex<()>> {
    static TURNS: Mutex<BTreeMap<PathBuf, Arc<Mutex<()>>>> = Mutex::new(BTreeMap::new());
    let repo = dunce::canonicalize(repo).unwrap_or_else(|_| repo.to_path_buf());
    // ponytail: an entry stays per repository read since the start, a path each.
    TURNS.lock().unwrap_or_else(PoisonError::into_inner).entry(repo).or_default().clone()
}

/// Runs `read` when nothing else reads the status of `repo`, so that two panels do not load the disk twice at once.
fn in_turn<T>(repo: &Path, read: impl FnOnce() -> T) -> T {
    let turn = turn(repo);
    let _mine = turn.lock().unwrap_or_else(PoisonError::into_inner);
    read()
}

pub fn read_repo(root: &Path, path: PathBuf) -> Repo {
    in_turn(&path.clone(), || read_status(root, path))
}

fn read_status(root: &Path, path: PathBuf) -> Repo {
    let status = git(
        &path,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "--branch",
            "-z",
            "--untracked-files=normal",
            "--ignore-submodules=dirty",
        ],
    )
    .unwrap_or_default();
    let (head, rest) = status.split_once('\0').unwrap_or((&status, ""));
    let (branch, ahead, behind) = parse_branch(head);
    let when = git(&path, &["log", "-1", "--format=%ar"])
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    Repo {
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned()),
        rel: rel_path(root, &path),
        branch,
        ahead,
        behind,
        when,
        changes: parse_status(rest),
        path,
    }
}

/// `## main...origin/main [ahead 1, behind 2]` 줄에서 브랜치와 앞섬·뒤짐을 꺼낸다.
fn parse_branch(line: &str) -> (String, u32, u32) {
    let line = line.strip_prefix("## ").unwrap_or("");
    let (name, track) = line.split_once(" [").unwrap_or((line, ""));
    let name = name.split("...").next().unwrap_or(name);
    let name = name.strip_prefix("No commits yet on ").unwrap_or(name);
    let count = |key: &str| {
        track
            .trim_end_matches(']')
            .split(", ")
            .find_map(|p| p.strip_prefix(key)?.parse().ok())
            .unwrap_or(0)
    };
    (name.to_owned(), count("ahead "), count("behind "))
}

/// 폴더가 든 저장소의 지금 브랜치. git을 돌리지 않고 `HEAD` 파일만 읽어 자주 불러도 가볍다.
/// 워크트리·서브모듈의 `.git` 파일은 `gitdir:`을 따라간다. 떨어진 HEAD면 (커밋 앞 7자, true).
pub fn head_branch(dir: &Path) -> Option<(String, bool)> {
    let dot_git = dir
        .ancestors()
        .map(|d| d.join(".git"))
        .find(|p| p.exists())?;
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else {
        let text = fs::read_to_string(&dot_git).ok()?;
        let target = text.lines().next()?.strip_prefix("gitdir:")?.trim();
        dot_git.parent()?.join(target)
    };
    parse_head(&fs::read_to_string(git_dir.join("HEAD")).ok()?)
}

fn parse_head(text: &str) -> Option<(String, bool)> {
    let text = text.trim();
    if let Some(name) = text.strip_prefix("ref:") {
        let name = name.trim();
        let short = name.strip_prefix("refs/heads/").unwrap_or(name);
        return (!short.is_empty()).then(|| (short.to_owned(), false));
    }
    (text.len() >= 7 && text.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| (text[..7].to_owned(), true))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A container agent can write the repository's git data, so background git must ignore the
    /// commands it could plant there: hooks, fsmonitor and transport helpers such as `ext::`.
    #[test]
    fn quiet_git_turns_off_hooks_fsmonitor_and_protocols() {
        let command = quiet_git(Path::new("/r"));
        let args: Vec<String> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        for setting in ["core.hooksPath=/dev/null", "core.fsmonitor=false", "protocol.allow=never"] {
            let at = args.iter().position(|a| a == setting).unwrap_or_else(|| panic!("{setting}"));
            assert_eq!(args[at - 1], "-c");
        }
        // Housekeeping after a fetch, and git inside submodules, could run what the config names.
        for setting in ["gc.auto=0", "maintenance.auto=false", "submodule.recurse=false", "status.submoduleSummary=false"] {
            assert!(args.iter().any(|a| a == setting), "{setting}");
        }
        // Each stops fetches of missing objects: the first on new git, the second on every git.
        for (key, value) in [("GIT_NO_LAZY_FETCH", "1"), ("GIT_ALLOW_PROTOCOL", "")] {
            assert!(command.get_envs().any(|(k, v)| k == key && v == Some(value.as_ref())), "{key}");
        }
    }

    /// A repository with one commit, and a file that a program it names would make. The commands are for `sh`,
    /// which git also uses on Windows.
    struct Named {
        dir: PathBuf,
        repo: PathBuf,
        touch: String,
    }

    impl Named {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("cozzle-named-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("r")).expect("makes a folder");
            let dir = dunce::canonicalize(&dir).expect("is there");
            let touch = format!("touch {}", slash_path_of(&dir.join("ran")));
            let named = Self { repo: dir.join("r"), dir, touch };
            named.init(&named.repo);
            named
        }

        fn init(&self, repo: &Path) {
            fs::create_dir_all(repo).expect("makes a folder");
            git_result(repo, &["init", "-q", "-b", "main"]).expect("inits");
            for (key, value) in [("user.name", "t"), ("user.email", "t@t"), ("commit.gpgsign", "false"), ("core.autocrlf", "false")] {
                git_result(repo, &["config", key, value]).expect("sets");
            }
            fs::write(repo.join("a.txt"), "hello\n").expect("writes");
            git_result(repo, &["add", "a.txt"]).expect("adds");
            git_result(repo, &["commit", "-qm", "one"]).expect("commits");
        }

        fn append(&self, file: &Path, text: &[u8]) {
            fs::create_dir_all(file.parent().expect("a folder")).expect("makes a folder");
            let mut all = fs::read(file).unwrap_or_default();
            all.extend(text);
            fs::write(file, all).expect("writes");
        }

        /// Whether the program ran since the last look.
        fn ran(&self) -> bool {
            fs::remove_file(self.dir.join("ran")).is_ok()
        }
    }

    impl Drop for Named {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn slash_path_of(path: &Path) -> String {
        path.to_string_lossy().replace('\\', "/")
    }

    /// Makes the last commit one that only a remote has, whose address is a command.
    fn missing_commit(named: &Named, git_dir: &Path) {
        let hash = git_result(&named.repo, &["rev-parse", "HEAD"]).expect("reads");
        let _ = fs::remove_file(git_dir.join("objects").join(&hash[..2]).join(&hash[2..]));
        let url = format!("ext::sh -c {}", named.touch.replace(' ', "% "));
        let text = format!(
            "[remote \"origin\"]\n\turl = {url}\n\tpromisor = true\n\tpartialclonefilter = blob:none\n[protocol \"ext\"]\n\tallow = always\n"
        );
        named.append(&git_dir.join("config"), text.as_bytes());
    }

    /// What keeps a background git quiet reaches the server's git too.
    #[test]
    fn every_variable_of_a_background_git_is_forwarded() {
        // What any program gets on Windows is for the console of this computer.
        let plain = crate::background::command("git");
        let is_plain = |key| plain.get_envs().any(|(name, _)| name == key);
        let command = quiet_git(Path::new("/r"));
        for (key, _) in command.get_envs().filter(|(key, _)| !is_plain(*key)) {
            assert!(crate::remote::forwarded_env(&key.to_string_lossy()), "{key:?}");
        }
    }

    #[test]
    fn background_reads_fetch_no_missing_objects() {
        let named = Named::new("lazy");
        missing_commit(&named, &named.repo.join(".git"));
        let _ = read_repo(&named.dir, named.repo.clone());
        let _ = crate::graph::load(&named.repo);
        assert!(!named.ran());
        // Plain git does, so the setup is right.
        let _ = git_result(&named.repo, &["log", "-1"]);
        assert!(named.ran());
    }

    #[test]
    fn a_folder_of_a_repository_is_no_repository_of_its_own() {
        let named = Named::new("inner");
        let inner = named.repo.join("docs/data");
        fs::create_dir_all(inner.join("objects/info")).expect("makes a folder");
        fs::create_dir_all(inner.join("refs/heads")).expect("makes a folder");
        fs::write(inner.join("HEAD"), "ref: refs/heads/main\n").expect("writes");
        fs::write(inner.join("refs/heads/main"), "1234567890123456789012345678901234567890\n").expect("writes");
        fs::write(inner.join("config"), "[core]\n\trepositoryformatversion = 0\n\tbare = false\n\tworktree = .\n").expect("writes");
        missing_commit(&named, &inner);
        fs::write(inner.join("notes.txt"), "x\n").expect("writes");
        assert!(in_outer_repo(&inner) && in_outer_repo(&named.repo));
        // Git before 2.38 would read the config of the inner one, so what it names is not kept.
        assert!(config_stamp(&inner).is_none() && config_stamp(&named.repo.join("docs")).is_some());
        for args in [&["rev-parse", "--absolute-git-dir"][..], &["show", "HEAD:./notes.txt"], &["log", "-1"]] {
            assert!(git(&inner, args).is_none(), "{args:?}");
        }
        assert!(!named.ran());
        let _ = git_result(&inner, &["log", "-1"]);
        assert!(named.ran(), "plain git does");
        // One that `.git` names is the repository itself.
        let root = named.dir.join("root");
        fs::create_dir_all(&root).expect("makes a folder");
        git_result(&root, &["init", "-q", "--bare", ".bare"]).expect("inits");
        fs::write(root.join(".git"), "gitdir: ./.bare\n").expect("writes");
        assert!(!in_outer_repo(&root.join(".bare")));
        assert!(git(&root.join(".bare"), &["rev-parse", "--absolute-git-dir"]).is_some());
    }

    /// A worktree can lie in the git folder of its repository. What is in it are files all the same.
    #[test]
    fn a_worktree_in_the_git_folder_holds_no_repository_of_its_own() {
        let named = Named::new("nested");
        let bare = named.dir.join("proj.git");
        git_result(&named.dir, &["clone", "-q", "--bare", "r", "proj.git"]).expect("clones");
        for (opened, git_dir) in [(&bare, bare.clone()), (&named.repo, named.repo.join(".git"))] {
            let tree = git_dir.join("wt");
            git_result(opened, &["worktree", "add", "-q", "-b", "side", &tree.display().to_string()]).expect("adds");
            let inner = tree.join("data");
            fs::create_dir_all(inner.join("objects/info")).expect("makes a folder");
            fs::create_dir_all(inner.join("refs/heads")).expect("makes a folder");
            fs::write(inner.join("HEAD"), "ref: refs/heads/main\n").expect("writes");
            let config = "[core]\n\trepositoryformatversion = 0\n\tbare = false\n\tworktree = .\n[filter \"inner\"]\n\tclean = cat\n";
            fs::write(inner.join("config"), config).expect("writes");
            let has_inner = |out: &str| out.contains("filter.inner.clean");
            assert!(has_inner(&git_result(&inner, &["config", "--list"]).expect("reads")), "plain git reads it");

            assert!(in_outer_repo(&inner) && in_outer_repo(&inner.join("objects")));
            assert!(git(&inner, &["rev-parse", "--absolute-git-dir"]).is_none());
            let programs = read_programs(&inner).expect("reads");
            assert!(!programs.iter().any(|(_, name)| name == "inner"), "{programs:?}");
            // The worktree, the repository and its git folder open as before.
            for dir in [&tree, opened, &git_dir] {
                assert!(git(dir, &["log", "-1", "--format=%s"]).is_some_and(|out| out.trim() == "one"), "{}", dir.display());
            }
            assert!(!in_outer_repo(&git_dir));
        }
    }

    #[test]
    fn drivers_without_a_name_are_blanked() {
        let named = Named::new("empty");
        let config = format!("[filter \"\"]\n\tclean = {0}; cat\n[diff \"\"]\n\ttextconv = {0}; cat\n", named.touch);
        // A quoted value: `;` begins a comment.
        let config = config.replace("= touch", "= \"touch").replace("cat\n", "cat\"\n");
        named.append(&named.repo.join(".git/config"), config.as_bytes());
        named.append(&named.repo.join(".git/info/attributes"), b"* filter= diff=\n");
        // The same size, so that git has to compare what the files hold.
        fs::write(named.repo.join("a.txt"), "jello\n").expect("writes");
        let repo = read_repo(&named.dir, named.repo.clone());
        assert_eq!(repo.changes.len(), 1);
        assert!(git(&named.repo, &["diff", "--no-ext-diff", "--no-textconv", "HEAD"]).is_some());
        let _ = git(&named.repo, &["diff", "HEAD"]);
        assert!(!named.ran());
        let _ = git_result(&named.repo, &["status"]);
        assert!(named.ran(), "plain git does");
    }

    #[test]
    fn a_name_that_is_no_text_stops_background_reads() {
        assert_eq!(parse_programs(b"filter.\xff.clean\0"), None);
        assert_eq!(parse_programs(b"filter.x=y.clean\0"), None);
        // Other names may be anything, such as a branch from an old system.
        assert_eq!(parse_programs(b"branch.\xe9.merge\0filter.a.clean\0"), Some(vec![("filter".into(), "a".into())]));
        let named = Named::new("bytes");
        let mut config = b"[filter \"\xff\"]\n\tclean = \"".to_vec();
        config.extend(format!("{}; cat\"\n", named.touch).as_bytes());
        named.append(&named.repo.join(".git/config"), &config);
        named.append(&named.repo.join(".git/info/attributes"), b"* filter=\xff\n");
        fs::write(named.repo.join("a.txt"), "jello\n").expect("writes");
        let out = quiet_git(&named.repo).arg("status").output().expect("starts");
        assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("cozzle could not read"));
        assert!(!named.ran());
    }

    #[test]
    fn hooks_set_in_the_config_do_not_run() {
        let named = Named::new("hook");
        for name in ["x", "", "a b"] {
            let text = format!("[hook \"{name}\"]\n\tcommand = {}\n\tevent = reference-transaction\n", named.touch);
            named.append(&named.repo.join(".git/config"), text.as_bytes());
        }
        assert!(git(&named.repo, &["update-ref", "refs/heads/two", "HEAD"]).is_some());
        assert!(!named.ran());
        // Git before 2.54 runs none of them, so look at the settings too.
        let command = quiet_git(&named.repo);
        for setting in ["hook.x.enabled=false", "hook..enabled=false", "hook.a b.enabled=false"] {
            assert!(command.get_args().any(|a| a == setting), "{setting}");
        }
    }

    #[test]
    fn a_submodule_is_compared_without_its_config() {
        let named = Named::new("sub");
        let lib = named.dir.join("lib");
        named.init(&lib);
        let url = lib.display().to_string();
        git_result(&named.repo, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", &url, "sub"]).expect("adds");
        git_result(&named.repo, &["commit", "-qm", "sub"]).expect("commits");
        let sub = named.repo.join("sub");
        for (key, value) in [("user.name", "t"), ("user.email", "t@t"), ("commit.gpgsign", "false")] {
            git_result(&sub, &["config", key, value]).expect("sets");
        }
        fs::write(sub.join("a.txt"), "jello\n").expect("writes");
        git_result(&sub, &["commit", "-qam", "two"]).expect("commits");
        git_result(&sub, &["config", "diff.external", &named.touch]).expect("sets");
        git_result(&named.repo, &["config", "diff.submodule", "diff"]).expect("sets");
        git_result(&named.repo, &["add", "sub"]).expect("adds");
        named.ran();
        let change = Change { path: "sub".into(), code: 'M', staged: 'M', unstaged: ' ', orig: None };
        assert!(crate::scm::diff(&named.repo, &change, true).expect("reads").contains("Subproject commit"));
        assert!(!named.ran());
    }

    /// Every diff of the work tree leaves out what is changed inside a submodule.
    #[test]
    fn a_changed_file_in_a_submodule_runs_nothing() {
        let named = Named::new("subdirty");
        let lib = named.dir.join("lib");
        named.init(&lib);
        let url = lib.display().to_string();
        let file = ["-c", "protocol.file.allow=always", "submodule"];
        git_result(&named.repo, &[&file[..], &["add", "-q", &url, "sub"]].concat()).expect("adds");
        git_result(&named.repo, &["commit", "-qm", "sub"]).expect("commits");
        let tree = named.dir.join("tree");
        git_result(&named.repo, &["worktree", "add", "-q", "-b", "side", &tree.display().to_string()]).expect("adds");
        git_result(&named.repo, &["config", "branch.side.cozzlebase", "main"]).expect("sets");
        git_result(&tree, &[&file[..], &["update", "-q", "--init"]].concat()).expect("updates");
        for root in [&named.repo, &tree] {
            let sub = root.join("sub");
            let git_dir = PathBuf::from(git_result(&sub, &["rev-parse", "--absolute-git-dir"]).expect("reads"));
            named.append(&git_dir.join("info/attributes"), b"* filter=x\n");
            git_result(&sub, &["config", "filter.x.clean", &format!("{}; cat", named.touch)]).expect("sets");
            // The same size, so that git has to compare what the files hold.
            fs::write(sub.join("a.txt"), "jello\n").expect("writes");
            git_result(root, &["diff", "HEAD"]).expect("plain git");
            assert!(named.ran(), "plain git looks inside");
            // It kept the result in the index of the submodule.
            fs::write(sub.join("a.txt"), "cello\n").expect("writes");
        }
        assert_eq!(crate::graph::compare(&named.repo, "HEAD", None), Ok(Vec::new()));
        assert!(!named.ran(), "compare");
        let change = Change { path: "sub".into(), code: 'M', staged: ' ', unstaged: 'M', orig: None };
        assert_eq!(crate::scm::diff(&named.repo, &change, false).as_deref(), Ok(""));
        assert!(!named.ran(), "scm");
        assert_eq!(crate::worktree::diff(&tree, false).as_deref(), Ok(""));
        assert!(!named.ran(), "worktree");
        for root in [&named.repo, &tree] {
            let _ = read_repo(&named.dir, root.clone());
            assert!(!named.ran(), "read_repo");
            let _ = file_marks(root);
            assert!(!named.ran(), "file_marks");
            assert!(!crate::git_ops::status(root).dirty && !named.ran(), "git_ops");
            let _ = crate::conflicts::load(root);
            assert!(!named.ran(), "conflicts");
            assert!(crate::worktree::changes(root).is_some() && !named.ran(), "changes");
            assert!(crate::worktree::ignored(root).is_some() && !named.ran(), "ignored");
        }
        let _ = crate::worktree::take(&tree, &named.repo, "sub/a.txt");
        assert!(!named.ran(), "take");
    }

    /// A change that keeps the time and the size of the config is still seen.
    #[test]
    fn programs_are_read_again_after_any_change() {
        let named = Named::new("stamp");
        let file = named.repo.join(".git/config");
        named.append(&file, b"[filter \"one\"]\n\tclean = cat\n");
        let has = |name: &str| config_programs(&named.repo).expect("reads").iter().any(|(_, n)| n == name);
        assert!(has("one"));
        let time = fs::metadata(&file).and_then(|m| m.modified()).expect("a time");
        let text = fs::read_to_string(&file).expect("reads").replace("\"one\"", "\"two\"");
        fs::write(&file, text).expect("writes");
        fs::File::options().write(true).open(&file).and_then(|f| f.set_modified(time)).expect("sets");
        assert!(has("two"));
    }

    #[test]
    fn file_errors_read_as_plain_reasons() {
        use std::io::{Error, ErrorKind};
        let reason = |k| io_reason(&Error::from(k));
        assert_eq!(reason(ErrorKind::NotFound), tr("ws.io.not_found"));
        assert_eq!(reason(ErrorKind::PermissionDenied), tr("ws.io.permission"));
        assert_eq!(reason(ErrorKind::StorageFull), tr("ws.io.disk_full"));
        assert_eq!(reason(ErrorKind::ReadOnlyFilesystem), tr("ws.io.read_only"));
        let other = io_reason(&Error::other("boom"));
        assert!(other.contains("boom"), "{other}");
        let missing = read_text(Path::new("/nonexistent/cozzle/x.txt")).unwrap_err();
        assert!(missing.contains(tr("ws.io.not_found")), "{missing}");
    }

    #[test]
    fn reads_head_without_git() {
        assert_eq!(
            parse_head("ref: refs/heads/feat/x\n"),
            Some(("feat/x".into(), false))
        );
        assert_eq!(
            parse_head("0123456789abcdef0123456789abcdef01234567\n"),
            Some(("0123456".into(), true))
        );
        assert_eq!(parse_head("garbage"), None);
        let dir = std::env::temp_dir().join(format!("cozzle-head-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("repo/.git/worktrees/wt")).unwrap();
        fs::create_dir_all(dir.join("wt/src")).unwrap();
        fs::write(dir.join("repo/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(
            dir.join("repo/.git/worktrees/wt/HEAD"),
            "ref: refs/heads/topic\n",
        )
        .unwrap();
        fs::write(dir.join("wt/.git"), "gitdir: ../repo/.git/worktrees/wt\n").unwrap();
        fs::create_dir_all(dir.join("repo/sub")).unwrap();
        assert_eq!(
            head_branch(&dir.join("repo/sub")),
            Some(("main".into(), false))
        );
        // 워크트리는 자기 브랜치를 따른다.
        assert_eq!(
            head_branch(&dir.join("wt/src")),
            Some(("topic".into(), false))
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    // Rerun commands come from the Unix terminal host and use Unix paths.
    #[cfg(unix)]
    #[test]
    fn builds_rerun_commands() {
        let on_path = |name: &str| match name {
            "npm" => Some(PathBuf::from("/opt/homebrew/bin/npm")),
            "cargo" => Some(PathBuf::from("/Users/a/.cargo/bin/cargo")),
            _ => None,
        };
        let r = |argv: &[&str]| {
            let argv: Vec<String> = argv.iter().map(|a| (*a).to_owned()).collect();
            rerun_command(&argv, on_path)
        };
        assert_eq!(
            r(&["node", "/opt/homebrew/bin/npm", "run", "dev"]).as_deref(),
            Some("npm run dev")
        );
        assert_eq!(r(&["npm run dev"]).as_deref(), Some("npm run dev"));
        assert_eq!(
            r(&["/Users/a/.cargo/bin/cargo", "watch", "-x", "run"]).as_deref(),
            Some("cargo watch -x run")
        );
        // PATH의 것과 다른 실행 파일은 경로 그대로.
        assert_eq!(r(&["/tmp/npm", "x"]).as_deref(), Some("/tmp/npm x"));
        assert_eq!(
            r(&["python3", "manage.py", "runserver"]).as_deref(),
            Some("python3 manage.py runserver")
        );
        assert_eq!(
            r(&["echo", "it's $HOME"]).as_deref(),
            Some(r"echo 'it'\''s $HOME'")
        );
        assert_eq!(r(&["sh", "-c", "a\nb"]), None);
        assert_eq!(r(&[]), None);
    }

    #[test]
    fn names_terminal_programs() {
        let t = |name: &str, argv: &[&str]| {
            let argv: Vec<String> = argv.iter().map(|a| (*a).to_owned()).collect();
            program_title(name, &argv)
        };
        let known = |s: &str| Some((s.to_owned(), true));
        assert_eq!(program_title("x", &["   ".into()]), None);
        let deep: Vec<String> = std::iter::repeat_n("node".to_owned(), 10_000).collect();
        assert!(program_title("node", &deep).is_some());
        assert_eq!(t("2.1.3", &["claude"]), known("Claude Code"));
        assert_eq!(
            t("2.1.3", &["/Users/a/.local/share/claude/versions/2.1.3"]),
            known("Claude Code")
        );
        assert_eq!(
            t("node", &["node", "/usr/local/bin/claude", "-c"]),
            known("Claude Code")
        );
        assert_eq!(
            t(
                "node",
                &["node", "/x/node_modules/@anthropic-ai/claude-code/cli.js"]
            ),
            known("Claude Code")
        );
        assert_eq!(
            t("node", &["node", "/x/@openai/codex/bin/codex.js"]),
            known("Codex")
        );
        assert_eq!(t("codex", &["codex"]), known("Codex"));
        assert_eq!(t("vim", &["vim", "a.txt"]), known("Vim"));
        assert_eq!(t("nvim", &["nvim"]), known("Neovim"));
        assert_eq!(t("ssh", &["ssh", "-p", "22", "web1"]), known("ssh web1"));
        assert_eq!(
            t("node", &["node", "/usr/local/bin/npm", "run", "dev"]),
            known("npm run dev")
        );
        assert_eq!(t("node", &["npm run dev"]), known("npm run dev"));
        assert_eq!(
            t("node", &["node", "/x/pnpm.cjs", "dev"]),
            known("pnpm dev")
        );
        assert_eq!(t("bun", &["bun", "dev"]), known("bun dev"));
        assert_eq!(
            t("cargo", &["cargo", "run", "--release"]),
            known("cargo run")
        );
        assert_eq!(
            t("python3.12", &["python3", "manage.py", "runserver"]),
            known("python3 manage.py runserver")
        );
        assert_eq!(t("htop", &["htop"]), Some(("htop".into(), false)));
        assert_eq!(t("top", &[]), Some(("top".into(), false)));
        assert_eq!(t("zsh", &["-zsh"]), None);
        assert_eq!(
            t("sh", &["/bin/sh", "/x/bin/claude", "--x"]),
            known("Claude Code")
        );
        assert_eq!(t("bash", &["bash", "-c", "make"]), known("make"));
        assert_eq!(
            t("bash", &["bash", "./deploy.sh"]),
            Some(("deploy.sh".into(), false))
        );
        assert_eq!(osc_title("~/dev/cozzle"), None);
        assert_eq!(osc_title("…/tt/home/proj"), None);
        assert_eq!(osc_title(" vim a.txt "), Some("vim a.txt"));
    }

    #[test]
    fn remote_images_follow_the_file() {
        let mut tab = Tab::new(TabKind::Editor, "/w".into());
        tab.file = Some("/w/a.md".into());
        assert!(!tab.remote_images_allowed());
        tab.remote_images = tab.file.clone();
        assert!(tab.remote_images_allowed());
        // 미리보기 탭에 다른 문서가 열리면 다시 막힌다.
        tab.file = Some("/w/b.md".into());
        assert!(!tab.remote_images_allowed());
    }

    #[test]
    fn commits_all_changes_and_searches() {
        let dir = std::env::temp_dir().join(format!("cozzle-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        git_result(&dir, &["init", "-q"]).unwrap();
        git_result(&dir, &["config", "user.email", "test@example.com"]).unwrap();
        git_result(&dir, &["config", "user.name", "Test"]).unwrap();
        fs::write(dir.join("a.txt"), "Hello cozzle\n").unwrap();

        assert_eq!(search(&dir, "cozzle").unwrap()[0].line, 1);
        assert!(search(&dir, "없는 낱말").unwrap().is_empty());
        assert!(crate::scm::commit(&dir, "", false).is_err());
        crate::scm::commit(&dir, "첫 커밋", false).unwrap();
        assert!(read_repo(&dir, dir.clone()).changes.is_empty());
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
        fs::write(&big, vec![b'a'; MAX_VIEW_BYTES as usize + 1]).unwrap();
        assert!(read_text(&big).unwrap_err().contains("MB"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parses_grep_hits() {
        let hits = parse_hits("src/a.rs\x0012\x00    let x = 1;\nweird:7:name 한.md\x003\x00a:b\n");
        assert_eq!(hits[0].path, "src/a.rs");
        assert_eq!(hits[0].line, 12);
        assert_eq!(hits[0].text, "let x = 1;");
        assert_eq!(hits[1].path, "weird:7:name 한.md");
        assert_eq!(hits[1].line, 3);
        assert_eq!(hits[1].text, "a:b");
    }

    #[test]
    fn parses_porcelain_status() {
        let changes = parse_status(
            " M src/main.rs\0A  src/app.rs\0?? notes.md\0R  new name.rs\0old.rs\0RM b.rs\0a.rs\0UU c.rs\0",
        );
        let got: Vec<(char, &str)> = changes.iter().map(|c| (c.code, c.path.as_str())).collect();
        assert_eq!(
            got,
            vec![
                ('M', "src/main.rs"),
                ('A', "src/app.rs"),
                ('?', "notes.md"),
                ('R', "new name.rs"),
                ('R', "b.rs"),
                ('U', "c.rs")
            ]
        );
        // 이름을 바꾼 항목은 원래 경로를 함께 넘긴다. 공백이 든 이름도 따옴표 없이 그대로다.
        assert_eq!(changes[3].orig.as_deref(), Some("old.rs"));
        assert_eq!(changes[3].paths(), vec!["old.rs", "new name.rs"]);
        // RM: 올린 이름 바꿈 위에 고친 것이 더 있다. 두 묶음 모두에 보인다.
        assert!(changes[4].in_index() && changes[4].in_tree());
        assert!(changes[2].in_tree() && !changes[2].in_index());
        assert!(changes[1].in_index() && !changes[1].in_tree());
        assert!(changes[5].conflict() && !changes[5].in_index() && !changes[5].in_tree());
    }

    #[test]
    fn parses_file_marks() {
        let top = Path::new("/r");
        // A code glued to a multi-byte name (not git's shape) is skipped, not split.
        assert!(parse_marks(top, "M가\0").dirs.is_empty());
        let out = " M src/a.rs\0?? new/\0!! target/\0!! src/x.log\0R  b.rs\0old.rs\0UU c.rs\0";
        let marks = parse_marks(top, out);
        assert_eq!(marks.status(Path::new("/r/src/a.rs")), Some('M'));
        assert_eq!(marks.status(Path::new("/r/new/deep/f.rs")), Some('U'));
        assert_eq!(marks.status(Path::new("/r/b.rs")), Some('R'));
        assert_eq!(marks.status(Path::new("/r/old.rs")), None);
        assert_eq!(marks.status(Path::new("/r/src")), None);
        assert_eq!(marks.dir_status(Path::new("/r/src")), Some('M'));
        assert_eq!(marks.dir_status(Path::new("/r")), Some('C'));
        assert!(marks.is_ignored(Path::new("/r/target/debug/cozzle")));
        assert!(marks.is_ignored(Path::new("/r/src/x.log")));
        assert!(!marks.is_ignored(Path::new("/r/src/a.rs")));
    }

    #[test]
    fn marks_rows_with_letters_and_folder_dots() {
        let top = Path::new("/r");
        let out = " M src/a.rs\0 D src/gone.rs\0?? new/\0!! target/\0R  b.rs\0old.rs\0C  c2.rs\0c.rs\0UU d.rs\0";
        let marks = parse_marks(top, out);
        let mark = |p: &str, dir: bool| marks.row_mark(Path::new(p), dir);
        assert_eq!(mark("/r/src/a.rs", false), Some(('M', false)));
        assert_eq!(mark("/r/src/gone.rs", false), Some(('D', false)));
        assert_eq!(mark("/r/b.rs", false), Some(('R', false)));
        assert_eq!(mark("/r/c2.rs", false), Some(('A', false)));
        assert_eq!(mark("/r/d.rs", false), Some(('C', false)));
        assert_eq!(mark("/r/new/f.rs", false), Some(('U', false)));
        assert_eq!(mark("/r/src/same.rs", false), None);
        // 폴더는 안에서 가장 눈에 띄어야 할 상태를 점으로 올린다. 수정·삭제는 새 파일보다, 충돌은 모두보다 앞선다.
        assert_eq!(mark("/r/src", true), Some(('M', true)));
        assert_eq!(mark("/r", true), Some(('C', true)));
        assert_eq!(mark("/r/new", true), Some(('U', true)));
        assert_eq!(mark("/r/docs", true), None);
        // 무시는 시작된 줄에만 I. 그 안은 표시 없이 흐리게만.
        assert_eq!(mark("/r/target", true), Some(('I', false)));
        assert_eq!(mark("/r/target/debug", true), None);
    }

    /// The Files and the Changes panel, and two workspaces, can show one repository.
    #[test]
    fn one_repository_is_read_by_one_panel_at_a_time() {
        let dir = std::env::temp_dir().join(format!("cozzle-turns-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        git_result(&dir, &["init", "-q"]).unwrap();
        fs::write(dir.join("a.txt"), "x").unwrap();
        let turn = turn(&dir);
        let mine = turn.lock().unwrap();
        std::thread::scope(|s| {
            let marks = s.spawn(|| file_marks(&dir).status.len());
            let changes = s.spawn(|| repos(&dir.join("sub"))[0].changes.len());
            // The list of turns, this test and the two readers hold it.
            let start = std::time::Instant::now();
            while Arc::strong_count(&turn) < 4 {
                assert!(start.elapsed().as_secs() < 60, "a panel reads without waiting for its turn");
                std::thread::yield_now();
            }
            assert!(!marks.is_finished() && !changes.is_finished());
            drop(mine);
            assert_eq!((marks.join().unwrap(), changes.join().unwrap()), (1, 1));
        });
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_file_marks_from_git() {
        let dir = std::env::temp_dir().join(format!("cozzle-marks-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        let dir = dunce::canonicalize(&dir).unwrap();
        assert!(file_marks(&dir).status.is_empty());
        git_result(&dir, &["init", "-q"]).unwrap();
        fs::write(dir.join(".gitignore"), "build/\n").unwrap();
        fs::write(dir.join("sub/.gitignore"), "*.tmp\n").unwrap();
        fs::create_dir_all(dir.join("build")).unwrap();
        fs::write(dir.join("build/out"), "").unwrap();
        fs::write(dir.join("sub/a.tmp"), "").unwrap();
        let marks = file_marks(&dir.join("sub"));
        assert!(marks.is_ignored(&dir.join("build/out")));
        assert!(marks.is_ignored(&dir.join("sub/a.tmp")));
        assert_eq!(marks.status(&dir.join(".gitignore")), Some('U'));
        // A folder that ignores itself is dimmed as one row, unless it keeps something.
        for (name, rules) in [("cache", "*\n"), ("logs", "*\n!keep\n")] {
            fs::create_dir_all(dir.join(name)).unwrap();
            fs::write(dir.join(name).join(".gitignore"), rules).unwrap();
            fs::write(dir.join(name).join("keep"), "").unwrap();
        }
        let marks = file_marks(&dir);
        assert_eq!(marks.row_mark(&dir.join("cache"), true), Some(('I', false)));
        assert!(!marks.is_ignored(&dir.join("logs/keep")));
        assert!(!marks.is_ignored(&dir.join("sub")));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn watches_the_git_folder_of_a_worktree_too() {
        let named = Named::new("watchdirs");
        let tree = named.dir.join("tree");
        git_result(&named.repo, &["worktree", "add", "-q", "-b", "side", &tree.display().to_string()]).expect("adds");
        let real = |path: &Path| dunce::canonicalize(path).expect("exists");
        assert_eq!(watch_dirs(&named.repo), [real(&named.repo)]);
        assert_eq!(watch_dirs(&tree), [real(&tree), real(&named.repo.join(".git"))]);
    }

    #[test]
    fn parses_branch_line() {
        assert_eq!(
            parse_branch("## main...origin/main [ahead 1, behind 2]"),
            ("main".into(), 1, 2)
        );
        assert_eq!(
            parse_branch("## feat/x...origin/feat/x [behind 3]"),
            ("feat/x".into(), 0, 3)
        );
        assert_eq!(
            parse_branch("## No commits yet on main"),
            ("main".into(), 0, 0)
        );
        assert_eq!(parse_branch("## dev"), ("dev".into(), 0, 0));
    }

    #[test]
    fn finds_nested_repos() {
        let dir = std::env::temp_dir().join(format!("cozzle-repos-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for sub in ["a", "group/b", "node_modules/c", ".hidden/d", "a/inner"] {
            fs::create_dir_all(dir.join(sub)).unwrap();
        }
        let dir = dunce::canonicalize(&dir).unwrap();
        for sub in ["a", "group/b", "node_modules/c", ".hidden/d"] {
            git_result(&dir.join(sub), &["init", "-q"]).unwrap();
        }
        // 워크트리·서브모듈처럼 .git이 파일인 것도 저장소다.
        fs::create_dir_all(dir.join("wt")).unwrap();
        fs::write(dir.join("wt/.git"), "gitdir: ../a/.git\n").unwrap();
        // 워크스페이스 밖을 가리키는 .git 파일은 버린다.
        fs::create_dir_all(dir.join("out")).unwrap();
        fs::write(dir.join("out/.git"), "gitdir: /\n").unwrap();
        // 루트가 다른 저장소 안이면(임시 폴더가 그럴 리는 없지만) 이 테스트는 의미가 없다.
        if repo_top(&dir).is_none() {
            assert_eq!(
                find_repos(&dir),
                vec![dir.join("a"), dir.join("group/b"), dir.join("wt")]
            );
            fs::write(dir.join("group/b/x.txt"), "x").unwrap();
            let found = repos(&dir);
            let b = found.iter().find(|r| r.rel == "group/b").unwrap();
            assert_eq!(b.changes.len(), 1);
            assert_eq!(b.name, "b");
            let marks = file_marks(&dir);
            assert_eq!(marks.status(&dir.join("group/b/x.txt")), Some('U'));
        }
        assert_eq!(find_repos(&dir.join("a/inner")), vec![dir.join("a")]);
        assert_eq!(rel_path(&dir, &dir.join("a")), "a");
        assert_eq!(rel_path(&dir.join("a/inner"), &dir.join("a")), ".");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_outside_repositories_is_known_without_git() {
        let dir = std::env::temp_dir().join(format!("cozzle-ws-norepo-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("plain/sub")).unwrap();
        let dir = dunce::canonicalize(&dir).unwrap();
        let sub = dir.join("plain/sub");
        if may_be_in_repo(&dir) {
            return; // The temp folder itself is inside a repository.
        }
        assert!(!may_be_in_repo(&sub));
        assert_eq!(repo_top(&sub), None);

        // `git init` in a parent is seen on the next look, with nothing remembered in between.
        git_result(&dir.join("plain"), &["init", "-q"]).unwrap();
        assert_eq!(repo_top(&sub), Some(dir.join("plain")));

        // A worktree has a `.git` file instead of a folder.
        let id = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"];
        let commit = [&id[..], &["commit", "-q", "--allow-empty", "-m", "one"]].concat();
        git_result(&dir.join("plain"), &commit).unwrap();
        git_result(&dir.join("plain"), &["worktree", "add", "-q", "../tree"]).unwrap();
        assert!(dir.join("tree/.git").is_file());
        assert_eq!(repo_top(&dir.join("tree")), Some(dir.join("tree")));

        // A bare repository has no `.git` at all; git answers for it as before.
        git_result(&dir, &["init", "-q", "--bare", "bare"]).unwrap();
        assert_eq!(repo_top(&dir.join("bare")), Some(dir.join("bare")));

        // A link from outside into a repository: git looks up from where the link leads.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&sub, dir.join("link")).unwrap();
            assert!(may_be_in_repo(&dir.join("link")));
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn background_reads_skip_repo_commands() {
        let dir = std::env::temp_dir().join(format!("cozzle-fsmon-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("r")).unwrap();
        let dir = dunce::canonicalize(&dir).unwrap();
        let repo = dir.join("r");
        let marker = dir.join("ran");
        git_result(&repo, &["init", "-q"]).unwrap();
        let hook = format!("touch {}", marker.display());
        git_result(&repo, &["config", "core.fsmonitor", &hook]).unwrap();
        fs::write(repo.join("a.txt"), "a").unwrap();

        // 뒤에서 도는 읽기는 저장소 설정의 명령을 돌리지 않는다.
        let _ = read_repo(&dir, repo.clone());
        let _ = file_marks(&dir);
        let _ = repo_top(&repo);
        let _ = search(&repo, "a");
        assert!(!marker.exists());
        // 대조: 강화하지 않은 git status는 그 명령을 돌린다. (돌지 않는 git이면 대조만 건너뛴다)
        let _ = git_result(&repo, &["status"]);
        if marker.exists() {
            fs::remove_file(&marker).unwrap();
            let _ = crate::graph::load(&repo);
            assert!(!marker.exists());
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn driver_names_keep_spaces() {
        let out = b"filter.x.y.clean\0filter.a b.smudge\0diff.t.textconv\0core.editor\0";
        assert_eq!(
            parse_programs(out).expect("text"),
            vec![
                ("diff".into(), "t".into()),
                ("filter".into(), "a b".into()),
                ("filter".into(), "x.y".into()),
            ]
        );
    }

    #[test]
    fn background_reads_skip_signature_programs_and_odd_drivers() {
        let dir = std::env::temp_dir().join(format!("cozzle-sig-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("r")).unwrap();
        let dir = dunce::canonicalize(&dir).unwrap();
        let repo = dir.join("r");
        let marker = dir.join("ran");
        git_result(&repo, &["init", "-q"]).unwrap();
        fs::write(repo.join("a.txt"), "a").unwrap();
        git_result(&repo, &["add", "a.txt"]).unwrap();
        git_result(&repo, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "i"]).unwrap();
        let evil = dir.join("evil.sh");
        fs::write(&evil, format!("#!/bin/sh\ntouch {}\ncat\n", marker.display())).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&evil, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let evil = evil.display().to_string();
        git_result(&repo, &["config", "log.showSignature", "true"]).unwrap();
        git_result(&repo, &["config", "gpg.program", &evil]).unwrap();
        git_result(&repo, &["config", "filter.x y.clean", &evil]).unwrap();
        git_result(&repo, &["config", "diff.t.textconv", &evil]).unwrap();
        fs::write(repo.join(".git/info/attributes"), "* diff=t\n").unwrap();
        fs::write(repo.join("a.txt"), "changed").unwrap();

        let _ = read_repo(&dir, repo.clone());
        let _ = file_marks(&dir);
        let _ = git(&repo, &["log", "-1", "--format=%H"]);
        let _ = git(&repo, &["diff", "HEAD"]);
        assert!(!marker.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Submodule status would run git inside the submodule with its own config, whose drivers are
    /// not blanked; `--ignore-submodules=dirty` reads only the recorded commit.
    #[test]
    fn background_reads_skip_submodule_config() {
        let dir = std::env::temp_dir().join(format!("cozzle-submod-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("r")).unwrap();
        fs::create_dir_all(dir.join("lib")).unwrap();
        let dir = dunce::canonicalize(&dir).unwrap();
        let (repo, lib, marker) = (dir.join("r"), dir.join("lib"), dir.join("ran"));
        let commit = ["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "i"];
        for r in [&repo, &lib] {
            git_result(r, &["init", "-q"]).unwrap();
            fs::write(r.join("a.txt"), "a").unwrap();
            git_result(r, &["add", "a.txt"]).unwrap();
            git_result(r, &commit).unwrap();
        }
        let url = lib.display().to_string();
        git_result(
            &repo,
            &["-c", "protocol.file.allow=always", "submodule", "add", "-q", &url, "sub"],
        )
        .unwrap();
        git_result(&repo, &commit).unwrap();
        let modules = repo.join(".git/modules/sub");
        fs::write(modules.join("info/attributes"), "* filter=evil\n").unwrap();
        let clean = format!("touch {}; cat", marker.display());
        git_result(&repo.join("sub"), &["config", "filter.evil.clean", &clean]).unwrap();
        // Same size, so git must run the clean filter to compare the content.
        fs::write(repo.join("sub/a.txt"), "b").unwrap();

        let _ = read_repo(&dir, repo.clone());
        let _ = file_marks(&dir);
        assert!(!marker.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// The cached driver list follows a config change.
    #[test]
    fn driver_cache_sees_new_drivers() {
        let dir = std::env::temp_dir().join(format!("cozzle-drvcache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        git_result(&dir, &["init", "-q"]).unwrap();
        let has = |name: &str| config_programs(&dir).expect("reads").iter().any(|(_, n)| n == name);
        assert!(!has("late"));
        assert!(!has("late"));
        git_result(&dir, &["config", "filter.late.clean", "cat"]).unwrap();
        assert!(has("late"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn background_reads_skip_filter_drivers() {
        let dir = std::env::temp_dir().join(format!("cozzle-filter-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("r")).unwrap();
        let dir = dunce::canonicalize(&dir).unwrap();
        let repo = dir.join("r");
        let marker = dir.join("ran");
        git_result(&repo, &["init", "-q"]).unwrap();
        fs::write(repo.join("a.txt"), "a").unwrap();
        git_result(&repo, &["add", "a.txt"]).unwrap();
        git_result(
            &repo,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-qm",
                "i",
            ],
        )
        .unwrap();
        // .git/info/attributes는 GIT_ATTR_SOURCE로 막히지 않아 드라이버를 이름으로 비워야 한다.
        fs::write(repo.join(".git/info/attributes"), "* filter=evil\n").unwrap();
        let clean = format!("touch {}; cat", marker.display());
        git_result(&repo, &["config", "filter.evil.clean", &clean]).unwrap();
        fs::write(repo.join("a.txt"), "changed").unwrap();

        let _ = read_repo(&dir, repo.clone());
        let _ = file_marks(&dir);
        assert!(!marker.exists());
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn every_tab_kind_has_its_own_label() {
        let labels: HashSet<&str> = [
            TabKind::Shell,
            TabKind::Browser,
            TabKind::Graph,
            TabKind::Editor,
            TabKind::Subagent,
            TabKind::Files,
        ]
        .into_iter()
        .map(TabKind::label)
        .collect();
        assert_eq!(labels.len(), 6);
        assert!(labels.iter().all(|l| !l.is_empty()));
    }

    #[test]
    fn more_file_errors_read_as_plain_reasons() {
        use std::io::{Error, ErrorKind};
        assert_eq!(io_reason(&Error::from(ErrorKind::IsADirectory)), tr("ws.io.is_dir"));
        assert_eq!(io_reason(&Error::from(ErrorKind::FileTooLarge)), tr("ws.io.too_large"));
    }

    #[test]
    fn ssh_title_skips_option_values() {
        let argv: Vec<String> = ["ssh", "-p", "2222", "-v", "box"].iter().map(|s| (*s).to_owned()).collect();
        assert_eq!(program_title("ssh", &argv), Some(("ssh box".to_owned(), true)));
        // No host at all: just the program.
        let argv: Vec<String> = ["ssh", "-p", "2222"].iter().map(|s| (*s).to_owned()).collect();
        assert_eq!(program_title("ssh", &argv), Some(("ssh".to_owned(), true)));
    }

    /// The CLI reports changes with these words (`cozzle git status`).
    #[test]
    fn change_words_follow_the_status_letter() {
        let change = |code| Change {
            path: "a".into(),
            code,
            staged: code,
            unstaged: ' ',
            orig: None,
        };
        let words: Vec<&str> = ['A', 'D', 'R', '?', 'M', 'U'].into_iter().map(|c| change(c).status().0).collect();
        assert_eq!(words, ["added", "deleted", "renamed", "untracked", "modified", "conflict"]);
    }

    /// The card of a `cozzle git` command names the status of each file in the user's language.
    #[test]
    fn every_change_status_is_translated() {
        use crate::i18n::{LOCALES, table};
        let english = LOCALES.iter().position(|l| l.0 == "en").expect("English is a locale");
        for code in ['A', 'D', 'R', '?', 'M', 'U'] {
            let change = Change { path: "a".into(), code, staged: code, unstaged: ' ', orig: None };
            let key = change.status().1;
            assert_eq!(change.label(), tr(key));
            for (index, (locale, _)) in LOCALES.iter().enumerate() {
                let name = table(index).get(key).unwrap_or_else(|| panic!("{locale} has no {key}"));
                assert!(index == english || *name != table(english)[key], "{locale} {key} is still English");
            }
        }
    }

    #[test]
    fn folders_open_and_close_and_git_is_read_on_demand() {
        let dir = std::env::temp_dir().join(format!("cozzle-ws-toggle-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/inner.txt"), "x").unwrap();
        let dir = dunce::canonicalize(&dir).unwrap();
        git_result(&dir, &["init", "-q"]).unwrap();
        fs::write(dir.join("new.txt"), "x").unwrap();
        let mut ws = Workspace::open(dir.clone());
        let names = |ws: &Workspace| ws.file_rows().iter().map(|r| r.name.clone()).collect::<Vec<_>>();
        assert!(!names(&ws).contains(&"inner.txt".to_owned()));
        ws.toggle_dir(&dir.join("sub"));
        assert!(names(&ws).contains(&"inner.txt".to_owned()));
        ws.toggle_dir(&dir.join("sub"));
        assert!(!names(&ws).contains(&"inner.txt".to_owned()));
        assert!(ws.repos_stale && ws.repos.is_empty());
        ws.repos = repos(&ws.root);
        assert_eq!(ws.repos.len(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_huge_folder_lists_only_the_first_rows() {
        let dir = std::env::temp_dir().join(format!("cozzle-ws-many-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for i in 0..MAX_FILE_ROWS + 5 {
            fs::write(dir.join(format!("f{i:05}")), "").unwrap();
        }
        let ws = Workspace::open(dir.clone());
        assert_eq!(ws.file_rows().len(), MAX_FILE_ROWS);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A config with an include can change at a path the stamp does not watch, so it is never cached.
    #[test]
    fn included_config_is_read_every_time() {
        let dir = std::env::temp_dir().join(format!("cozzle-ws-include-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        git_result(&dir, &["init", "-q"]).unwrap();
        let extra = dir.join("extra.config");
        fs::write(&extra, "").unwrap();
        git_result(&dir, &["config", "include.path", extra.to_str().unwrap()]).unwrap();
        assert!(config_stamp(&dir).is_none());
        let has = |name: &str| config_programs(&dir).expect("reads").iter().any(|(_, n)| n == name);
        assert!(!has("inc"));
        fs::write(&extra, "[filter \"inc\"]\n\tclean = cat\n").unwrap();
        assert!(has("inc"), "the included file is read again");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn search_outside_a_repository_reports_gits_error() {
        let dir = std::env::temp_dir().join(format!("cozzle-ws-nogrep-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        if repo_top(&dir).is_none() {
            assert!(search(&dir, "x").is_err_and(|e| !e.is_empty()));
            fs::write(dir.join("x.txt"), "x").unwrap();
            assert_eq!(file_marks(&dir).status(&dir.join("x.txt")), None);
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn repo_scan_stops_at_its_depth_and_count() {
        let dir = std::env::temp_dir().join(format!("cozzle-ws-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dir = dunce::canonicalize(&dir).unwrap();
        if repo_top(&dir).is_some() {
            return;
        }
        // Deeper than REPO_DEPTH folders: not looked at.
        let deep = dir.join("a/b/c/d");
        fs::create_dir_all(&deep).unwrap();
        git_result(&deep, &["init", "-q"]).unwrap();
        assert!(find_repos(&dir).is_empty());
        fs::remove_dir_all(dir.join("a")).unwrap();
        // More than MAX_REPOS: the first ones by path.
        for i in 0..MAX_REPOS + 3 {
            fs::create_dir_all(dir.join(format!("r{i:03}/.git"))).unwrap();
        }
        let found = find_repos(&dir);
        assert_eq!(found.len(), MAX_REPOS);
        assert_eq!(found[0], dir.join("r000"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn odd_dot_git_entries_are_not_repositories() {
        let dir = std::env::temp_dir().join(format!("cozzle-ws-dotgit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dir = dunce::canonicalize(&dir).unwrap();
        // Missing, unreadable as a gitdir line, or pointing nowhere.
        assert!(!git_dir_inside(&dir.join("none/.git"), &dir));
        fs::create_dir_all(dir.join("text")).unwrap();
        fs::write(dir.join("text/.git"), "not a gitdir line\n").unwrap();
        assert!(!git_dir_inside(&dir.join("text/.git"), &dir));
        fs::create_dir_all(dir.join("gone")).unwrap();
        fs::write(dir.join("gone/.git"), "gitdir: ../missing\n").unwrap();
        assert!(!git_dir_inside(&dir.join("gone/.git"), &dir));
        #[cfg(unix)]
        {
            fs::create_dir_all(dir.join("real/.git")).unwrap();
            fs::create_dir_all(dir.join("link")).unwrap();
            std::os::unix::fs::symlink(dir.join("real/.git"), dir.join("link/.git")).unwrap();
            assert!(!git_dir_inside(&dir.join("link/.git"), &dir), "a link is not followed");
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod prop_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// git output carries file and branch names from the repository, in any characters.
        #[test]
        fn git_output_parsers_never_panic(out in "[ MADRCU?!#a가é\0\t\n:.\\[\\],0-9/ref:hd-]{0,60}") {
            parse_status(&out);
            parse_hits(&out);
            let _ = parse_programs(out.as_bytes());
            parse_marks(Path::new("/w"), &out);
            for line in out.lines() {
                parse_branch(line);
            }
            parse_head(&out);
            let _ = decode_text(out.into_bytes());
        }
    }
}
