//! 에이전트마다 따로 쓰는 git worktree. 여러 에이전트가 한 저장소에서 같은 파일을 고치다 부딪히지 않게
//! 저장소 옆 `<이름>.worktrees/<브랜치>`에 새 브랜치로 체크아웃해 준다.
//!
//! 만들기·병합·지우기는 사용자(또는 사용자의 에이전트)가 고른 동작이라 그래프 동작처럼 보통 git으로 돌리고,
//! 읽기만 하는 질문은 `quiet_git`으로 한다. 강제 옵션(`--force`, `-D`, `reset --hard`)은 쓰지 않는다.
//! 커밋하지 않은 변경이 있는 worktree는 지우지 않고 휴지통으로 보낸다.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use sha2::Digest as _;

use crate::git_ops::{self, NameKind, Op};
use crate::i18n::{tr, tr_args};
use crate::safe_dir::SafeDir;
use crate::workspace::{self as ws_git};

/// worktree 폴더의 `.git` 파일이 가리키는 곳으로 원래 저장소를 찾는다. git을 돌리지 않는다.
/// `<저장소>/.git/worktrees/<이름>`을 가리킬 때만 받는다(서브모듈·따로 둔 git 폴더는 아니다).
pub fn origin_of(root: &Path) -> Option<PathBuf> {
    let dot_git = root.join(".git");
    if !fs::symlink_metadata(&dot_git).ok()?.is_file() {
        return None;
    }
    parse_origin(root, &fs::read_to_string(dot_git).ok()?)
}

fn parse_origin(root: &Path, text: &str) -> Option<PathBuf> {
    let target = text.lines().next()?.strip_prefix("gitdir:")?.trim();
    let git_dir = root.join(target);
    let worktrees = git_dir.parent()?;
    if worktrees.file_name()? != "worktrees" {
        return None;
    }
    let dot_git = worktrees.parent()?;
    if dot_git.file_name()? != ".git" {
        return None;
    }
    let origin = dot_git.parent()?;
    Some(dunce::canonicalize(origin).unwrap_or_else(|_| origin.to_path_buf()))
}

/// 새 worktree가 들어갈 폴더: 저장소 옆 `<저장소 이름>.worktrees/<브랜치의 / 를 - 로>`.
/// 저장소 안에 두면 원래 저장소의 변경 목록과 파일 목록에 섞인다.
pub fn dir_for(origin: &Path, branch: &str) -> PathBuf {
    let name = origin
        .file_name()
        .map_or_else(|| "repo".into(), |n| n.to_string_lossy().into_owned());
    origin
        .with_file_name(format!("{name}.worktrees"))
        .join(branch.replace('/', "-"))
}

/// 자동 브랜치 이름. `agent-1`부터 아직 쓰지 않은 첫 번호.
pub fn next_name(taken: impl Fn(&str) -> bool) -> String {
    (1..)
        .map(|n| format!("agent-{n}"))
        .find(|name| !taken(name))
        .unwrap_or_default()
}

/// A git question that only reads. None when git fails.
fn ask(dir: &Path, args: &[&str]) -> Option<String> {
    answer(ws_git::quiet_git(dir).args(args))
}

/// `ask` about the path `rel` as it is written: a `:` or `*` in a name is no pattern.
fn ask_about(dir: &Path, args: &[&str], rel: &str) -> Option<String> {
    answer(ws_git::quiet_git(dir).env("GIT_LITERAL_PATHSPECS", "1").args(args).args(["--", rel]))
}

fn answer(git: &mut std::process::Command) -> Option<String> {
    let o = git.output().ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// 사용자의 git. 그래프 동작과 같은 방식이다.
fn user_git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = crate::background::command("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .stdin(Stdio::null())
        .output();
    git_ops::finish(output)
}

/// Uncommitted changes (new files included). None when git fails, which callers must not read as clean.
pub fn changes(dir: &Path) -> Option<usize> {
    // `dirty` keeps git from running status inside submodules, whose own config is not blanked.
    ask(
        dir,
        &["--no-optional-locks", "status", "--porcelain", "--untracked-files=normal", "--ignore-submodules=dirty"],
    )
    .map(|out| out.lines().count())
}

/// Commits only this worktree's detached HEAD reaches: no branch, tag or remote has them, and their reflog
/// goes with the worktree. None when git fails, which callers must not read as none.
pub fn unsaved(dir: &Path) -> Option<usize> {
    if ask(dir, &["symbolic-ref", "-q", "HEAD"]).is_some() {
        return Some(0);
    }
    let args = ["rev-list", "--count", "HEAD", "--not", "--branches", "--tags", "--remotes"];
    ask(dir, &args)?.trim().parse().ok()
}

/// The commit HEAD is on.
pub fn head(dir: &Path) -> Option<String> {
    ask(dir, &["rev-parse", "--verify", "-q", "HEAD"]).map(|hash| hash.trim().to_owned())
}

/// Puts a detached HEAD on a new branch with a free name, `worktree-<short hash>`, and returns the name.
pub fn keep_commits(dir: &Path) -> Result<String, String> {
    let hash = ask(dir, &["rev-parse", "--short", "HEAD"]).ok_or_else(|| tr("worktree.error.no_repo"))?;
    let name = format!("worktree-{}", hash.trim());
    let is_taken = |name: &str| ask(dir, &["rev-parse", "--verify", "-q", &format!("refs/heads/{name}")]).is_some();
    let free = std::iter::once(name.clone())
        .chain((2..).map(|n| format!("{name}-{n}")))
        .find(|name| !is_taken(name))
        .unwrap_or(name);
    user_git(dir, &["branch", "--no-track", &free, "HEAD"])?;
    Ok(free)
}

/// The files and folders Git ignores there, such as a local `.env`. They are in no commit. None when git fails.
pub fn ignored(dir: &Path) -> Option<Vec<String>> {
    let args = ["--no-optional-locks", "status", "--porcelain", "--ignored", "--untracked-files=normal", "--ignore-submodules=dirty"];
    let mut found: Vec<String> = ask(dir, &args)?.lines().filter_map(|l| l.strip_prefix("!! ")).map(str::to_owned).collect();
    found.extend(unwatched(dir, ".")?);
    Some(found)
}

/// Files at `rel` that Git was told not to look at, so that a change in one shows nowhere. None when git fails.
fn unwatched(dir: &Path, rel: &str) -> Option<Vec<String>> {
    let tracked = ask_about(dir, &["ls-files", "-v", "-z"], rel)?;
    let is_unwatched = |l: &&str| l.starts_with('S') || l.starts_with(|c: char| c.is_ascii_lowercase());
    let files = tracked.split('\0').filter(is_unwatched).filter_map(|l| l.get(2..));
    Some(files.filter(|f| fs::symlink_metadata(dir.join(f)).is_ok()).map(str::to_owned).collect())
}

/// 폴더가 든 저장소의 원래 저장소. worktree면 그 원래 저장소, 아니면 저장소 맨 위.
pub fn origin_for(dir: &Path) -> Option<PathBuf> {
    let top = ws_git::repo_top(dir)?;
    Some(origin_of(&top).unwrap_or(top))
}

/// 아직 브랜치도 폴더도 없는 자동 이름.
pub fn suggest(origin: &Path) -> String {
    next_name(|name| {
        ask(
            origin,
            &["rev-parse", "--verify", "-q", &format!("refs/heads/{name}")],
        )
        .is_some()
            || dir_for(origin, name).exists()
    })
}

/// Agents one fan-out may start, and fan-out worktrees one repository may hold at once.
/// An agent can be steered by text it read, so a single request cannot spawn without bound.
pub const MAX_AGENTS: usize = 4;
pub const MAX_FANOUT: usize = 8;
/// Longest prompt passed to fanned-out agents.
pub const MAX_PROMPT: usize = 16 * 1024;

/// Config keys kept on the worktree branch (`branch.<name>.<key>`); `git branch -d` drops them with the branch.
const BASE_KEY: &str = "cozzlebase";
const GROUP_KEY: &str = "cozzlefanout";

/// The prompt is untrusted data handed to an agent as one argument, never shell text.
/// NUL cannot travel in an environment variable or argv.
pub fn check_prompt(prompt: &str) -> Result<(), String> {
    if prompt.trim().is_empty() {
        return Err(tr("worktree.error.prompt_empty").into());
    }
    if prompt.contains('\0') || prompt.len() > MAX_PROMPT {
        return Err(tr("worktree.error.prompt_bad").into());
    }
    Ok(())
}

/// Shell line that starts `agent` with the prompt from `COZZLE_PROMPT` in the terminal environment.
/// The prompt is expanded inside double quotes, so the shell does not parse it again; the words before
/// it (`agent_cli::Cli::prompt`) keep a prompt that starts with `-` from being read as an option, and the
/// space after it keeps a prompt such as `update` from being read as that subcommand: Claude Code 2.1
/// looks for subcommands after `--` too. None for shells where the quoting does not hold and for agents
/// that cannot start with a prompt.
pub fn prompt_line(agent: &str, shell: &str) -> Option<String> {
    let start = crate::agent_cli::by_id(agent)?.prompt?;
    let name = Path::new(shell).file_name()?.to_str()?;
    matches!(name, "zsh" | "bash" | "sh" | "dash" | "ksh" | "fish")
        .then(|| format!("{agent} {start}\"$COZZLE_PROMPT \""))
}

/// How many more fan-out worktrees fit: per-request and per-repository caps.
pub fn fanout_room(existing: usize, wanted: usize) -> Result<(), String> {
    let max = max_agents();
    if max == 0 {
        return Err(tr("policy.off").into());
    }
    if wanted == 0 || wanted > max {
        return Err(tr_args("worktree.error.count", &[("max", &max)]));
    }
    if existing + wanted > MAX_FANOUT {
        return Err(tr_args(
            "worktree.error.too_many",
            &[("max", &MAX_FANOUT), ("n", &existing)],
        ));
    }
    Ok(())
}

/// Agents one fan-out may start, lowered by the organization's policy (0: fan-out is off).
pub fn max_agents() -> usize {
    crate::policy::current().fan_out_max(MAX_AGENTS)
}

/// A fan-out id: the time in milliseconds, which is unique enough within one repository.
pub fn new_group() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    format!("f{ms:x}")
}

fn config_get(origin: &Path, branch: &str, key: &str) -> Option<String> {
    ask(origin, &["config", "--get", &format!("branch.{branch}.{key}")])
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// The branch or commit the worktree branch started from. The value lives in the repository config,
/// which is not trusted, so only a plain branch name or a full commit id is accepted.
pub fn base_of(origin: &Path, branch: &str) -> Option<String> {
    let base = config_get(origin, branch, BASE_KEY)?;
    let commit = base.len() == 40 && base.chars().all(|c| c.is_ascii_hexdigit());
    (commit || git_ops::check_name(origin, &base, NameKind::Branch).is_ok()).then_some(base)
}

/// The fan-out a worktree branch was started by, if any.
pub fn group_of(origin: &Path, branch: &str) -> Option<String> {
    config_get(origin, branch, GROUP_KEY)
}

/// Worktrees of the repository that came from a fan-out, with their group. Asked every few seconds while a
/// worktree is open, so one git process reads the groups of all branches.
pub fn fanout_list(origin: &Path) -> Vec<(Entry, String)> {
    let pattern = format!(r"^branch\..*\.{GROUP_KEY}$");
    let groups = ask(origin, &["config", "-z", "--get-regexp", &pattern]).unwrap_or_default();
    let groups = parse_groups(&groups);
    list(origin)
        .into_iter()
        .filter_map(|e| {
            let group = groups.get(e.branch.as_deref()?).filter(|group| !group.is_empty())?;
            Some((e, (*group).to_owned()))
        })
        .collect()
}

/// The group of each branch in the output of `git config -z --get-regexp`: `<key>\n<value>\0`. The last one counts.
fn parse_groups(text: &str) -> HashMap<&str, &str> {
    text.split('\0')
        .filter_map(|entry| {
            let (key, group) = entry.split_once('\n')?;
            let branch = key.strip_prefix("branch.")?.strip_suffix(GROUP_KEY)?.strip_suffix('.')?;
            Some((branch, group.trim()))
        })
        .collect()
}

/// The other worktrees of `me`'s fan-out.
pub fn siblings_in(all: &[(Entry, String)], me: &Path) -> Vec<Entry> {
    let Some(group) = all.iter().find(|(e, _)| e.path == me).map(|(_, g)| g) else {
        return Vec::new();
    };
    all.iter()
        .filter(|(e, g)| g == group && e.path != me)
        .map(|(e, _)| e.clone())
        .collect()
}

pub fn siblings(worktree: &Path) -> Vec<Entry> {
    origin_of(worktree).map_or_else(Vec::new, |origin| siblings_in(&fanout_list(&origin), worktree))
}

/// Creates a worktree on a new branch (an automatic name when none is given) and returns (folder, branch).
/// Records the base (the repository's current branch, or its commit when detached)
/// and the fan-out group on the new branch.
pub fn add_in(
    origin: &Path,
    branch: Option<&str>,
    group: Option<&str>,
) -> Result<(PathBuf, String), String> {
    let branch = match branch.map(str::trim).filter(|b| !b.is_empty()) {
        Some(name) => name.to_owned(),
        None => suggest(origin),
    };
    git_ops::check_name(origin, &branch, NameKind::Branch)?;
    let dir = dir_for(origin, &branch);
    if dir.exists() {
        return Err(tr_args(
            "worktree.error.exists",
            &[("path", &dir.display())],
        ));
    }
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let path = dir.to_string_lossy().into_owned();
    let base = match ws_git::head_branch(origin) {
        Some((name, false)) => Some(name),
        _ => ask(origin, &["rev-parse", "--verify", "-q", "HEAD"]).map(|h| h.trim().to_owned()),
    };
    user_git(origin, &["worktree", "add", "-b", &branch, &path])?;
    // A missing record only hides the base in `diff`; the worktree itself is fine.
    for (key, value) in [(BASE_KEY, base.as_deref()), (GROUP_KEY, group)] {
        if let Some(value) = value {
            let _ = user_git(origin, &["config", &format!("branch.{branch}.{key}"), value]);
        }
    }
    Ok((dir, branch))
}

/// The commit where the worktree's branch left its recorded base (`git merge-base <base> HEAD`).
pub fn fork_point(worktree: &Path) -> Option<String> {
    let origin = origin_of(worktree)?;
    let branch = match ws_git::head_branch(worktree)? {
        (name, false) => name,
        _ => return None,
    };
    let base = base_of(&origin, &branch)?;
    ask(worktree, &["merge-base", &base, "HEAD"]).map(|h| h.trim().to_owned())
}

/// Changes of the worktree since it left its base: committed and uncommitted (tracked) changes as a
/// diff or `--stat`, then untracked files as `?? <path>` lines.
pub fn diff(worktree: &Path, stat: bool) -> Result<String, String> {
    if origin_of(worktree).is_none() {
        return Err(tr("worktree.error.not_worktree").into());
    }
    let from = fork_point(worktree).ok_or_else(|| tr("worktree.error.no_base"))?;
    let mut args = vec!["diff", "--no-ext-diff", "--no-textconv", "--no-color", "--ignore-submodules=dirty"];
    if stat {
        args.push("--stat");
    }
    args.extend([from.as_str(), "--"]);
    let mut out = ask(worktree, &args).ok_or_else(|| tr("worktree.error.no_base"))?;
    let untracked = ask(worktree, &["ls-files", "--others", "--exclude-standard", "-z"]).unwrap_or_default();
    for path in untracked.split('\0').filter(|p| !p.is_empty()) {
        out.push_str(&format!("?? {path}\n"));
    }
    Ok(out)
}

/// A path inside a worktree given by a user or agent: relative, without `..`, `.git` or a symlink on the way.
fn inside(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = Path::new(rel);
    let plain = !rel.as_os_str().is_empty()
        && rel.components().all(|c| matches!(c, std::path::Component::Normal(n) if n != ".git"));
    if !plain {
        return Err(tr_args("worktree.error.bad_path", &[("path", &rel.display())]));
    }
    let mut at = root.to_path_buf();
    for part in rel.components() {
        at.push(part);
        if fs::symlink_metadata(&at).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(tr_args("worktree.error.bad_path", &[("path", &rel.display())]));
        }
    }
    Ok(at)
}

/// Looks whether one file can be copied as it is in the `from` worktree into `to` (the repository or another
/// worktree). Runs git. The window has to look too before the copy: git does not see unsaved text in an editor.
/// Refuses when `to` has uncommitted changes to that file, so nothing unsaved is overwritten,
/// and when the file is missing or not a regular file in `from`. Ignored files count as changes:
/// a local `.env` there exists only in that folder. So does an existing file that Git does not know by that name.
pub fn look_to_take(from: &Path, to: &Path, rel: &str) -> Result<Taking, String> {
    let source = inside(from, rel)?;
    let target = inside(to, rel)?;
    if !fs::symlink_metadata(source).is_ok_and(|m| m.is_file()) {
        return Err(tr_args("worktree.error.no_file", &[("path", &rel)]));
    }
    let seen = stamp(&target);
    let status = ["--no-optional-locks", "status", "--porcelain", "--ignored", "--untracked-files=normal", "--ignore-submodules=dirty"];
    let dirty = ask_about(to, &status, rel).ok_or_else(|| tr("worktree.error.no_repo"))?;
    let unwatched = unwatched(to, rel).ok_or_else(|| tr("worktree.error.no_repo"))?;
    // The status is also empty for a name that Git does not know: one that differs only in case, or a file in a
    // submodule.
    let is_known = || ask_about(to, &["ls-files", "-z"], rel).is_some_and(|known| !known.is_empty());
    let is_unknown = seen.is_some() && !is_known();
    if !dirty.trim().is_empty() || !unwatched.is_empty() || is_unknown {
        return Err(tr_args("worktree.error.take_dirty", &[("path", &rel)]));
    }
    Ok(Taking { from: from.to_path_buf(), to: to.to_path_buf(), rel: rel.to_owned(), seen, allowed: None })
}

/// The answer when something is no longer what was looked at.
pub const CHANGED: &str = "the worktree changed meanwhile; try again";

/// A file that `look_to_take` allows to copy.
pub struct Taking {
    from: PathBuf,
    to: PathBuf,
    rel: String,
    seen: Stamp,
    /// The `content_id` that the user allowed. None: nobody was asked about one.
    allowed: Option<String>,
}

impl Taking {
    /// Copies only the content that the user allowed.
    pub fn only(self, allowed: String) -> Self {
        Self { allowed: Some(allowed), ..self }
    }

    /// The file it writes.
    pub fn target(&self) -> PathBuf {
        self.to.join(&self.rel)
    }

    /// Copies the file and gives the checkout it went into. It is read once and no link is followed. The target is
    /// replaced only when all of it is there.
    pub fn copy(self) -> Result<PathBuf, String> {
        let rel = Path::new(&self.rel);
        let name = rel.file_name().ok_or_else(|| tr_args("worktree.error.bad_path", &[("path", &self.rel)]))?;
        let source = open_folder(&self.from, rel, false).and_then(|folder| folder.read(name)).map_err(|e| e.to_string())?;
        let folder = open_folder(&self.to, rel, true).map_err(|e| e.to_string())?;
        let part = std::ffi::OsString::from(format!(".cozzle-take-{}", crate::ipc::token()));
        let written = self.write(source, &folder, &part, name);
        if written.is_err() {
            let _ = folder.remove(&part);
        }
        written.map(|()| self.to)
    }

    /// Writes `source` to the new file `part` and gives it the `name` of the target.
    fn write(&self, mut source: fs::File, folder: &SafeDir, part: &OsStr, name: &OsStr) -> Result<(), String> {
        let text = |e: std::io::Error| e.to_string();
        let mut file = folder.create_private(part).map_err(text)?;
        let (mut hash, mut buffer) = (sha2::Sha256::new(), vec![0; 64 << 10]);
        loop {
            let read = source.read(&mut buffer).map_err(text)?;
            if read == 0 {
                break;
            }
            hash.update(&buffer[..read]);
            file.write_all(&buffer[..read]).map_err(text)?;
        }
        let content = hex(&crate::file_ops::file_digest(&hash.finalize()));
        if self.allowed.as_ref().is_some_and(|allowed| *allowed != content) {
            return Err(CHANGED.into());
        }
        let permissions = source.metadata().map_err(text)?.permissions();
        file.set_permissions(permissions).map_err(text)?;
        drop(file);
        // The window goes on while git looks, and the user can save there.
        inside(&self.to, &self.rel)?;
        if stamp(&self.target()) != self.seen {
            return Err(tr_args("worktree.error.take_dirty", &[("path", &self.rel)]));
        }
        folder.rename(part, name).map_err(text)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The folder of the file `rel` below `root`, reached through no link. `makes` the folders that are missing.
fn open_folder(root: &Path, rel: &Path, makes: bool) -> std::io::Result<SafeDir> {
    let mut at = SafeDir::open(&dunce::canonicalize(root)?)?;
    for part in rel.parent().into_iter().flat_map(Path::components) {
        let name = part.as_os_str();
        if makes && at.find(name)?.is_none() {
            at.create_dir(name)?;
        }
        at = at.folder(name.to_str().ok_or(std::io::ErrorKind::InvalidInput)?)?;
    }
    Ok(at)
}

/// Both halves without the look of the window, for tests that have none.
#[cfg(test)]
pub fn take(from: &Path, to: &Path, rel: &str) -> Result<(), String> {
    look_to_take(from, to, rel)?.copy().map(|_| ())
}

/// The size of a file and when it was last written. None: there is no file.
type Stamp = Option<(u64, Option<std::time::SystemTime>)>;

fn stamp(path: &Path) -> Stamp {
    let meta = fs::symlink_metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

/// 원래 저장소에 딸린 worktree 하나.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    /// 떨어진 HEAD면 None.
    pub branch: Option<String>,
}

/// `git worktree list --porcelain`에서 원래 저장소(첫 항목)를 뺀 것들.
fn parse_list(text: &str) -> Vec<Entry> {
    text.split("\n\n")
        .filter_map(|block| {
            let mut path = None;
            let mut branch = None;
            for line in block.lines() {
                if let Some(p) = line.strip_prefix("worktree ") {
                    path = Some(PathBuf::from(p));
                } else if let Some(b) = line.strip_prefix("branch ") {
                    branch = Some(b.strip_prefix("refs/heads/").unwrap_or(b).to_owned());
                }
            }
            Some(Entry {
                path: path?,
                branch,
            })
        })
        .skip(1)
        .collect()
}

pub fn list(origin: &Path) -> Vec<Entry> {
    ask(origin, &["worktree", "list", "--porcelain"])
        .map(|text| parse_list(&text))
        .unwrap_or_default()
}

/// Refuses a worktree whose git folder holds something that would be lost with it.
pub fn check_closable(worktree: &Path) -> Result<(), String> {
    let git_dir = ask(worktree, &["rev-parse", "--absolute-git-dir"]).ok_or_else(|| tr("worktree.error.no_repo"))?;
    let git_dir = Path::new(git_dir.trim_end_matches(['\n', '\r']));
    // Git refuses both. Pruning would delete commits that are only in the submodule.
    if git_dir.join("locked").exists() {
        return Err(tr("worktree.error.locked").into());
    }
    if git_dir.join("modules").exists() {
        return Err(tr("worktree.error.submodules").into());
    }
    // A rebase or bisect begun on a detached HEAD keeps the commit it began on in a file only.
    let read = |file: &str| fs::read_to_string(git_dir.join(file)).unwrap_or_default();
    let is_loose_rebase = ["rebase-merge/head-name", "rebase-apply/head-name"]
        .iter()
        .any(|file| read(file).trim() == "detached HEAD");
    let bisect = read("BISECT_START");
    let is_loose_bisect = bisect.trim().len() >= 40 && bisect.trim().chars().all(|c| c.is_ascii_hexdigit());
    if is_loose_rebase || is_loose_bisect {
        return Err(tr("worktree.error.stopped").into());
    }
    Ok(())
}

/// worktree를 떼어 낸다. 변경이 없으면 `git worktree remove`(강제 없이), 있으면 `discard`일 때만
/// 폴더를 휴지통으로 보내고 기록을 정리한다. 브랜치는 남긴다.
/// One with ignored files goes to the Trash too: `git worktree remove` would delete them for good. True when
/// it did. When the Trash does not take it, it stays.
pub fn remove(worktree: &Path, discard: bool) -> Result<bool, String> {
    remove_with(worktree, discard, crate::file_ops::trash)
}

fn remove_with(
    worktree: &Path,
    discard: bool,
    trash: impl Fn(&Path, &Path) -> Result<(), String>,
) -> Result<bool, String> {
    let origin = origin_of(worktree).ok_or_else(|| tr("worktree.error.not_worktree"))?;
    check_closable(worktree)?;
    let n = changes(worktree).ok_or_else(|| tr("worktree.error.no_repo"))?;
    if n == 0 && ignored(worktree).ok_or_else(|| tr("worktree.error.no_repo"))?.is_empty() {
        let path = worktree.to_string_lossy().into_owned();
        return user_git(&origin, &["worktree", "remove", &path]).map(|_| false);
    }
    if n > 0 && !discard {
        return Err(tr("worktree.error.dirty").into());
    }
    let parent = worktree.parent().ok_or_else(|| tr("worktree.error.not_worktree"))?;
    trash(parent, worktree)?;
    // Not `prune`: that also drops the record of a worktree on a disk that is not connected now. The folder is in
    // the Trash by now, so a record that stays is no failure.
    user_git(&origin, &["worktree", "remove", &worktree.to_string_lossy()]).ok();
    Ok(true)
}

/// What became of a merge.
#[derive(Debug, PartialEq)]
pub enum Merged {
    /// `branch` is merged. The worktree is still there: `close_merged` closes it.
    Done { branch: String },
    /// It stopped on conflicts, which the user resolves in the repository.
    Conflict,
}

/// Merges `commit` of the worktree's branch into the branch checked out in its repository, and nothing that came
/// after it. Does not start with uncommitted changes, and closes nothing.
pub fn merge(worktree: &Path, commit: &str) -> Result<Merged, String> {
    let origin = origin_of(worktree).ok_or_else(|| tr("worktree.error.not_worktree"))?;
    let branch = match ws_git::head_branch(worktree) {
        Some((name, false)) => name,
        _ => return Err(tr("worktree.error.detached").into()),
    };
    if changes(worktree).ok_or_else(|| tr("worktree.error.no_repo"))? > 0 {
        return Err(tr("worktree.error.dirty").into());
    }
    let op = crate::git_guard::merge_of_branch(&origin, branch.clone(), commit.to_owned())?;
    let (result, _) = crate::conflicts::run(&origin, &op);
    if let Err(error) = result {
        return if crate::conflicts::load(&origin).active() {
            Ok(Merged::Conflict)
        } else {
            Err(error)
        };
    }
    // With `--squash` or `--no-commit` in the user's config, git ends well without a merge.
    if !git_ops::merged(&origin, commit) {
        return Err(tr("worktree.error.unfinished").into());
    }
    Ok(Merged::Done { branch })
}

/// Closes the worktree whose `branch` was merged, and deletes the branch with `branch -d` (merged ones only). True
/// when that worked. The merge runs hooks and time passes after it, so a worktree that left the branch or has
/// commits by now that were not merged stays.
pub fn close_merged(worktree: &Path, branch: &str) -> Result<bool, String> {
    let origin = origin_of(worktree).ok_or_else(|| tr("worktree.error.not_worktree"))?;
    let is_on_branch = ws_git::head_branch(worktree) == Some((branch.to_owned(), false));
    if !is_on_branch || !git_ops::merged(&origin, &format!("refs/heads/{branch}")) {
        return Err(tr("worktree.error.changed").into());
    }
    remove(worktree, false)?;
    let delete = Op::DeleteBranch { name: branch.to_owned(), force: false };
    Ok(git_ops::run(&origin, &delete).is_ok())
}

/// Closes another worktree of a merged one's fan-out like Close Worktree. One with uncommitted changes or unsaved
/// commits goes to the Trash with `discard`, and stays without. `seen`: the commit HEAD was on before the merge.
/// Nobody decided about a later one, which can be on no branch, so it stays then in any case.
pub fn close_other(worktree: &Path, seen: Option<&str>, discard: bool) -> Result<(), String> {
    if head(worktree).as_deref() != seen {
        return Err(tr("worktree.error.changed").into());
    }
    let holds_work = changes(worktree) != Some(0) || unsaved(worktree) != Some(0);
    if holds_work && !discard {
        return Err(tr("worktree.error.dirty").into());
    }
    remove(worktree, discard).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn finds_origin_and_names() {
        let root = Path::new("/work/app.worktrees/agent-1");
        assert_eq!(
            parse_origin(root, "gitdir: /work/app/.git/worktrees/agent-1\n"),
            Some(PathBuf::from("/work/app"))
        );
        // 서브모듈·따로 둔 git 폴더는 worktree가 아니다.
        assert_eq!(parse_origin(root, "gitdir: /work/app/.git/modules/x"), None);
        assert_eq!(parse_origin(root, "gitdir: /git/app/worktrees/x"), None);
        assert_eq!(
            dir_for(Path::new("/work/app"), "feat/x"),
            PathBuf::from("/work/app.worktrees/feat-x")
        );
        assert_eq!(next_name(|n| n == "agent-1" || n == "agent-2"), "agent-3");
    }

    #[test]
    fn parses_list() {
        let text = "worktree /w/app\nHEAD 1\nbranch refs/heads/main\n\n\
                    worktree /w/app.worktrees/a\nHEAD 2\nbranch refs/heads/feat/a\n\n\
                    worktree /w/app.worktrees/b\nHEAD 3\ndetached\n";
        assert_eq!(
            parse_list(text),
            vec![
                Entry {
                    path: "/w/app.worktrees/a".into(),
                    branch: Some("feat/a".into())
                },
                Entry {
                    path: "/w/app.worktrees/b".into(),
                    branch: None
                },
            ]
        );
    }

    /// Text that would run commands if a shell parsed it again.
    const HOSTILE: &str = "it's \"quoted\" $(touch CANARY) `touch CANARY` ; touch CANARY; rm -rf \"$NOPE\"\n-- second line $HOME\\";

    #[test]
    fn prompt_reaches_the_agent_verbatim() {
        assert!(prompt_line("rm", "/bin/zsh").is_none());
        assert!(prompt_line("aider", "/bin/zsh").is_none(), "no way to start with a task");
        assert!(prompt_line("claude", "/usr/bin/pwsh").is_none());
        assert!(check_prompt("").is_err() && check_prompt("a\0b").is_err());
        assert!(check_prompt(HOSTILE).is_ok());
        let base = std::env::temp_dir().join(format!("cozzle-prompt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let canary = base.join("CANARY");
        let prompt = HOSTILE.replace("CANARY", &canary.to_string_lossy());
        for shell in ["/bin/sh", "/bin/bash", "/bin/zsh", "/opt/homebrew/bin/fish", "/usr/bin/fish"] {
            if !Path::new(shell).exists() {
                continue;
            }
            let fish = shell.ends_with("fish");
            for cli in crate::agent_cli::ALL.iter().filter(|c| c.prompt.is_some()) {
                let agent = cli.id;
                let out = base.join(format!("{agent}.out"));
                let _ = fs::remove_file(&out);
                // A stand-in agent that writes its arguments, NUL-separated.
                let define = if fish {
                    "function stand_in; printf '%s\\0' $argv > $OUT; end"
                } else {
                    "stand_in() { printf '%s\\0' \"$@\" > \"$OUT\"; }"
                };
                // sh takes no function name with a hyphen.
                let line = prompt_line(agent, shell).unwrap().replacen(agent, "stand_in", 1);
                let ok = Command::new(shell)
                    .arg("-c")
                    .arg(format!("{define}\n{line}\n"))
                    .env("COZZLE_PROMPT", &prompt)
                    .env("OUT", &out)
                    .env("NOPE", base.join("nope"))
                    .status()
                    .unwrap()
                    .success();
                assert!(ok, "{shell}");
                let got = fs::read_to_string(&out).unwrap();
                // Words of their own come first; an option that takes the prompt keeps it in one argument.
                let words = cli.prompt.unwrap().replace(' ', "\0");
                assert_eq!(got, format!("{words}{prompt} \0"), "{shell} {agent}");
                assert!(!canary.exists(), "{shell} ran text from the prompt");
            }
        }
        fs::remove_dir_all(&base).unwrap();
    }

    /// Takes `asked` from a new worktree over `changed`, the same file in the repository with text that is not
    /// committed. It must be refused, and the text must still be there. Gives the worktree.
    fn refuses_to_take(repo: &crate::app::test_ui::Repo, asked: &str, changed: &str) -> PathBuf {
        let (dir, _) = add_in(&repo.work, Some("giver"), None).expect("makes");
        let source = dir.join(asked);
        fs::create_dir_all(source.parent().expect("a folder")).expect("makes");
        fs::write(&source, "theirs\n").expect("writes");
        fs::write(repo.work.join(changed), "mine\n").expect("writes");
        let refused = Err(tr_args("worktree.error.take_dirty", &[("path", &asked)]));
        assert_eq!(take(&dir, &repo.work, asked), refused);
        assert_eq!(fs::read_to_string(repo.work.join(changed)).expect("there"), "mine\n");
        dir
    }

    /// Git knows the file by the other name only, and shows no change for this one.
    #[test]
    fn take_refuses_a_changed_file_whose_name_differs_only_in_case() {
        let repo = crate::app::test_ui::Repo::new("wt-take-case");
        repo.commit("Readme.md", "base\n", "first");
        // Elsewhere they are two files.
        if repo.work.join("README.md").exists() {
            refuses_to_take(&repo, "README.md", "Readme.md");
        }
    }

    /// Git reads such a name as a pattern, unless told otherwise. Windows has no such names.
    #[cfg(not(windows))]
    #[test]
    fn take_reads_a_name_that_starts_with_a_colon_as_it_is() {
        let repo = crate::app::test_ui::Repo::new("wt-take-colon");
        fs::write(repo.work.join(":a.txt"), "base\n").expect("writes");
        repo.git(&["add", "--all"]);
        repo.git(&["commit", "-q", "-m", "first"]);
        let dir = refuses_to_take(&repo, ":a.txt", ":a.txt");
        repo.git(&["checkout", "-q", "--", "."]);
        fs::write(dir.join(":new.txt"), "theirs\n").expect("writes");
        for name in [":a.txt", ":new.txt"] {
            take(&dir, &repo.work, name).expect("unchanged or new");
            assert_eq!(fs::read_to_string(repo.work.join(name)).expect("there"), "theirs\n");
        }
    }

    /// The repository around a submodule shows no change of a file in it.
    #[test]
    fn take_refuses_a_changed_file_in_a_submodule() {
        let [library, repo] = ["wt-take-library", "wt-take-submodule"].map(crate::app::test_ui::Repo::new);
        library.commit("a.txt", "base\n", "first");
        let from = library.work.to_str().expect("utf-8");
        repo.git(&["-c", "protocol.file.allow=always", "submodule", "add", "-q", from, "sub"]);
        repo.git(&["commit", "-q", "-m", "first"]);
        refuses_to_take(&repo, "sub/a.txt", "sub/a.txt");
    }

    /// Git takes a moment to look, and the user can save the file in the window meanwhile.
    #[test]
    fn a_file_saved_while_git_looked_is_not_taken_over() {
        let repo = crate::app::test_ui::Repo::new("wt-saved");
        let [from, to] = ["theirs", "ours"].map(|name| repo.work.join(name));
        for dir in [&from.join("folder"), &to] {
            fs::create_dir_all(dir).expect("makes");
        }
        let target = to.join("folder/a.txt");
        fs::write(from.join("folder/a.txt"), "theirs\n").expect("writes");
        let copy = |seen: Stamp| {
            let (from, to) = (from.clone(), to.clone());
            Taking { from, to, rel: "folder/a.txt".into(), seen, allowed: None }.copy().map(|_| ())
        };
        let refused = Err(tr_args("worktree.error.take_dirty", &[("path", &"folder/a.txt")]));
        let missing = stamp(&target);
        fs::create_dir_all(to.join("folder")).expect("makes");
        fs::write(&target, "new\n").expect("writes");
        assert_eq!(copy(missing), refused);
        let seen = stamp(&target);
        fs::write(&target, "saved again\n").expect("writes");
        assert_eq!(copy(seen), refused);
        assert_eq!(fs::read_to_string(&target).expect("there"), "saved again\n");
        copy(stamp(&target)).expect("nothing changed");
        assert_eq!(fs::read_to_string(&target).expect("there"), "theirs\n");
    }

    #[test]
    fn take_writes_only_the_content_that_was_allowed() {
        let repo = crate::app::test_ui::Repo::new("wt-allowed");
        fs::create_dir(repo.work.join("folder")).expect("makes");
        repo.commit("folder/a.txt", "base\n", "first");
        let (dir, _) = add_in(&repo.work, Some("giver"), None).expect("makes");
        let (rel, source, target) = ("folder/a.txt", dir.join("folder/a.txt"), repo.work.join("folder/a.txt"));
        fs::write(&source, "allowed\n").expect("writes");
        let allowed = hex(&crate::file_ops::digest(&source, Some(1 << 20)).expect("reads"));
        let look = || look_to_take(&dir, &repo.work, rel).expect("clean").only(allowed.clone());
        let is_untouched = || {
            let names: Vec<_> = fs::read_dir(repo.work.join("folder")).expect("there").map(|e| e.expect("reads").file_name()).collect();
            assert_eq!(names, ["a.txt"], "nothing is left over");
            assert_eq!(fs::read_to_string(&target).expect("there"), "base\n");
        };
        let taking = look();
        fs::write(&source, "another\n").expect("writes");
        assert_eq!(taking.copy(), Err(CHANGED.to_owned()));
        is_untouched();
        #[cfg(unix)]
        {
            let taking = look();
            let elsewhere = dir.join("elsewhere.txt");
            fs::write(&elsewhere, "allowed\n").expect("writes");
            fs::remove_file(&source).expect("removes");
            std::os::unix::fs::symlink(&elsewhere, &source).expect("links");
            assert!(taking.copy().is_err(), "a link is not what was allowed");
            is_untouched();
            fs::remove_file(&source).expect("removes");
        }
        fs::write(&source, "allowed\n").expect("writes");
        look().copy().expect("it is what was allowed");
        assert_eq!(fs::read_to_string(&target).expect("there"), "allowed\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_taken_program_can_still_be_run() {
        use std::os::unix::fs::PermissionsExt as _;
        let repo = crate::app::test_ui::Repo::new("wt-program");
        repo.commit("a.sh", "base\n", "first");
        let (dir, _) = add_in(&repo.work, Some("giver"), None).expect("makes");
        fs::create_dir_all(dir.join("new/folder")).expect("makes");
        for rel in ["a.sh", "new/folder/b.sh"] {
            fs::write(dir.join(rel), "echo\n").expect("writes");
            fs::set_permissions(dir.join(rel), fs::Permissions::from_mode(0o755)).expect("sets");
            take(&dir, &repo.work, rel).expect("taken");
            let mode = fs::metadata(repo.work.join(rel)).expect("there").permissions().mode();
            assert_eq!(mode & 0o777, 0o755, "{rel}");
        }
    }

    #[test]
    fn reads_the_group_of_each_branch() {
        let text = "branch.agent-1.cozzlefanout\nf1\0branch.v1.2/Fix.cozzlefanout\nf1\0branch.agent-1.cozzlefanout\nf2\0";
        assert_eq!(parse_groups(text), HashMap::from([("agent-1", "f2"), ("v1.2/Fix", "f1")]));
        assert!(parse_groups("").is_empty());
    }

    #[test]
    fn limits_and_siblings() {
        assert!(fanout_room(0, 0).is_err());
        assert!(fanout_room(0, MAX_AGENTS).is_ok());
        assert!(fanout_room(0, MAX_AGENTS + 1).is_err());
        assert!(fanout_room(MAX_FANOUT - 2, 2).is_ok());
        assert!(fanout_room(MAX_FANOUT - 2, 3).is_err());
        let e = |p: &str| Entry {
            path: p.into(),
            branch: Some(p.into()),
        };
        let all = vec![
            (e("a"), "f1".to_owned()),
            (e("b"), "f1".to_owned()),
            (e("c"), "f2".to_owned()),
            (e("d"), "f1".to_owned()),
        ];
        assert_eq!(siblings_in(&all, Path::new("a")), vec![e("b"), e("d")]);
        assert_eq!(siblings_in(&all, Path::new("c")), vec![]);
        assert_eq!(siblings_in(&all, Path::new("x")), vec![]);
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_folder_is_moved_as_a_link() {
        let repo = crate::app::test_ui::Repo::new("wt-link");
        repo.commit(".gitignore", "target\n", "first");
        let base = repo.work.parent().expect("a parent").to_path_buf();
        let (shared, bin) = (base.join("shared"), base.join("bin"));
        fs::create_dir(&shared).expect("makes");
        fs::write(shared.join("kept"), "x").expect("writes");
        let (dir, _) = add_in(&repo.work, Some("linked"), None).expect("makes");
        std::os::unix::fs::symlink(&shared, dir.join("target")).expect("links");
        let moved = |_: &Path, path: &Path| fs::rename(path, &bin).map_err(|e| e.to_string());
        assert_eq!(remove_with(&dir, false, moved), Ok(true));
        assert!(fs::symlink_metadata(bin.join("target")).expect("is there").is_symlink());
        assert!(shared.join("kept").is_file());
    }

    /// Git no longer sees the folder of a worktree on a disk that was unplugged.
    #[test]
    fn removing_one_worktree_keeps_the_record_of_one_that_is_away() {
        let repo = crate::app::test_ui::Repo::new("wt-away");
        repo.commit("a.txt", "a\n", "first");
        let [(away, _), (gone, _)] = ["away", "gone"].map(|name| add_in(&repo.work, Some(name), None).expect("makes"));
        let base = repo.work.parent().expect("a parent");
        let (unplugged, bin) = (base.join("unplugged"), base.join("bin"));
        fs::rename(&away, &unplugged).expect("moves");
        fs::write(gone.join("a.txt"), "mine\n").expect("writes");
        let moved = |_: &Path, path: &Path| fs::rename(path, &bin).map_err(|e| e.to_string());
        assert_eq!(remove_with(&gone, true, moved), Ok(true));
        let left: Vec<PathBuf> = list(&repo.work).into_iter().map(|e| e.path).collect();
        assert_eq!(left, std::slice::from_ref(&away));
        fs::rename(&unplugged, &away).expect("moves back");
        assert_eq!(changes(&away), Some(0), "it is still a worktree");
    }

    /// The commit that is there.
    fn merge(dir: &Path) -> Result<Merged, String> {
        super::merge(dir, &head(dir).expect("a commit"))
    }

    #[test]
    fn a_merge_brings_only_the_commit_that_was_allowed() {
        let repo = crate::app::test_ui::Repo::new("wt-only");
        repo.commit("a.txt", "a\n", "first");
        let (dir, _) = add_in(&repo.work, Some("goes-on"), None).expect("makes");
        git(&dir, &["commit", "-q", "--allow-empty", "-m", "work"]);
        let allowed = head(&dir).expect("a commit");
        fs::write(dir.join("late.txt"), "late\n").expect("writes");
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "late"]);
        repo.commit("b.txt", "b\n", "here");
        assert_eq!(super::merge(&dir, &allowed), Ok(Merged::Done { branch: "goes-on".into() }));
        let made = ask(&repo.work, &["log", "-1", "--format=%P %s"]).expect("a merge");
        assert!(made.trim().ends_with(&format!("{allowed} Merge branch 'goes-on'")), "{made}");
        assert!(!repo.work.join("late.txt").exists());
        // What came later is in the worktree and its branch only.
        assert_eq!(close_merged(&dir, "goes-on"), Err(tr("worktree.error.changed").into()));
        assert!(dir.join("late.txt").is_file());
        git(&repo.work, &["cat-file", "-e", "refs/heads/goes-on:late.txt"]);
    }

    /// A program can leave the branch while the hooks of the merge run, or commit right after it.
    #[test]
    fn a_merged_worktree_with_new_commits_stays() {
        let repo = crate::app::test_ui::Repo::new("wt-moved-on");
        repo.commit("a.txt", "a\n", "first");
        for leaves in [true, false] {
            let name = if leaves { "leaves" } else { "goes-on" };
            let (dir, _) = add_in(&repo.work, Some(name), None).expect("makes");
            git(&dir, &["commit", "-q", "--allow-empty", "-m", "work"]);
            assert_eq!(merge(&dir), Ok(Merged::Done { branch: name.into() }));
            if leaves {
                git(&dir, &["switch", "-q", "--detach"]);
            }
            git(&dir, &["commit", "-q", "--allow-empty", "-m", "late"]);
            let last = head(&dir);
            assert_eq!(close_merged(&dir, name), Err(tr("worktree.error.changed").into()), "{name}");
            assert_eq!(head(&dir), last, "{name}");
        }
    }

    #[test]
    fn ignored_and_hidden_files_are_not_deleted_for_good() {
        let repo = crate::app::test_ui::Repo::new("wt-ignored");
        repo.commit(".gitignore", ".env\n", "first");
        let (dir, _) = add_in(&repo.work, Some("held"), None).expect("makes");
        fs::write(dir.join(".env"), "mine\n").expect("writes");
        assert_eq!((changes(&dir), ignored(&dir)), (Some(0), Some(vec![".env".to_owned()])));
        let kept = std::cell::Cell::new(false);
        let trash = |_: &Path, path: &Path| {
            kept.set(path.join(".env").is_file());
            fs::remove_dir_all(path).map_err(|e| e.to_string())
        };
        // A Trash that does not take it leaves everything as it was.
        assert!(remove_with(&dir, false, |_, _| Err("no Trash".into())).is_err());
        assert!(dir.join(".env").is_file() && list(&repo.work).len() == 1);
        assert_eq!(remove_with(&dir, false, trash), Ok(true));
        assert!(kept.get(), "the folder went to the Trash with its file");
        assert!(list(&repo.work).is_empty());
        git(&repo.work, &["rev-parse", "--verify", "-q", "refs/heads/held"]);
        // What Git would refuse stays too.
        let (dir, _) = add_in(&repo.work, Some("kept"), None).expect("makes");
        fs::write(dir.join(".env"), "mine\n").expect("writes");
        let git_dir = PathBuf::from(ask(&dir, &["rev-parse", "--absolute-git-dir"]).expect("git").trim());
        let never = |_: &Path, _: &Path| -> Result<(), String> { panic!("not moved") };
        git(&repo.work, &["worktree", "lock", &dir.to_string_lossy()]);
        assert_eq!(remove_with(&dir, true, never), Err(tr("worktree.error.locked").into()));
        assert_eq!(merge(&dir), Ok(Merged::Done { branch: "kept".into() }));
        assert_eq!(close_merged(&dir, "kept"), Err(tr("worktree.error.locked").into()));
        git(&repo.work, &["worktree", "unlock", &dir.to_string_lossy()]);
        fs::create_dir(git_dir.join("modules")).expect("makes");
        assert_eq!(remove_with(&dir, true, never), Err(tr("worktree.error.submodules").into()));
        fs::remove_dir(git_dir.join("modules")).expect("removes");
        // A change that Git was told not to look at counts as ignored.
        fs::remove_file(dir.join(".env")).expect("removes");
        for (on, off) in [("--skip-worktree", "--no-skip-worktree"), ("--assume-unchanged", "--no-assume-unchanged")] {
            git(&dir, &["update-index", on, ".gitignore"]);
            assert_eq!(ignored(&dir), Some(vec![".gitignore".to_owned()]), "{on}");
            assert!(take(&repo.work, &dir, ".gitignore").is_err(), "{on}");
            git(&dir, &["update-index", off, ".gitignore"]);
        }
        assert_eq!(ignored(&dir), Some(Vec::new()));
        // The config cannot hide new files.
        let (dir, _) = add_in(&repo.work, Some("new"), None).expect("makes");
        git(&repo.work, &["config", "status.showUntrackedFiles", "no"]);
        fs::write(dir.join("new.txt"), "mine\n").expect("writes");
        assert_eq!(changes(&dir), Some(1));
        assert!(remove(&dir, false).is_err() && dir.join("new.txt").is_file());
        fs::write(repo.work.join("new.txt"), "theirs\n").expect("writes");
        assert!(take(&dir, &repo.work, "new.txt").is_err(), "there is one already");
    }

    /// 임시 폴더의 저장소에서만 돈다.
    #[test]
    fn adds_merges_and_removes() {
        let base = std::env::temp_dir().join(format!("cozzle-wt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let origin = base.join("app");
        fs::create_dir_all(&origin).unwrap();
        let origin = dunce::canonicalize(&origin).unwrap();
        git(&origin, &["init", "-q", "-b", "main"]);
        fs::write(origin.join("a.txt"), "a\n").unwrap();
        git(&origin, &["add", "."]);
        git(&origin, &["commit", "-q", "-m", "first"]);

        let (dir, branch) = add_in(&origin, None, None).unwrap();
        assert_eq!(branch, "agent-1");
        assert_eq!(origin_of(&dir), Some(origin.clone()));
        assert_eq!(origin_for(&dir), Some(origin.clone()));
        assert_eq!(list(&origin).len(), 1);
        // 같은 이름은 다시 만들지 않는다. 자동 이름은 다음 번호.
        assert!(add_in(&origin, Some("agent-1"), None).is_err());
        let (other, second) = add_in(&origin, None, None).unwrap();
        assert_eq!(second, "agent-2");

        // 커밋하지 않은 변경이 있으면 병합도 지우기도 하지 않는다.
        fs::write(dir.join("b.txt"), "b\n").unwrap();
        assert!(merge(&dir).is_err());
        assert!(remove(&dir, false).is_err());
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "b"]);
        assert_eq!(merge(&dir).unwrap(), Merged::Done { branch: "agent-1".into() });
        assert!(dir.exists(), "merging closes nothing");
        assert_eq!(close_merged(&dir, "agent-1"), Ok(true), "the branch is deleted too");
        assert!(origin.join("b.txt").is_file());
        assert!(!dir.exists());

        // 닫기만: 브랜치는 남는다.
        remove(&other, false).unwrap();
        assert!(!other.exists());
        assert!(ask(&origin, &["rev-parse", "--verify", "-q", "refs/heads/agent-2"]).is_some());
        assert!(list(&origin).is_empty());

        // 충돌하면 원래 저장소에 멈춘 병합이 남는다.
        let (third, _) = add_in(&origin, Some("feat/x"), None).unwrap();
        fs::write(third.join("a.txt"), "x\n").unwrap();
        git(&third, &["commit", "-qam", "x"]);
        fs::write(origin.join("a.txt"), "y\n").unwrap();
        git(&origin, &["commit", "-qam", "y"]);
        assert_eq!(merge(&third).unwrap(), Merged::Conflict);
        assert!(third.exists());
        fs::remove_dir_all(&base).unwrap();
    }

    /// Base recording, diff, take and merge-and-close-others, in a temporary repository only.
    #[test]
    fn fanout_diff_take_and_close_others() {
        let base = std::env::temp_dir().join(format!("cozzle-fan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let origin = base.join("app");
        fs::create_dir_all(&origin).unwrap();
        let origin = dunce::canonicalize(&origin).unwrap();
        git(&origin, &["init", "-q", "-b", "main"]);
        fs::write(origin.join("a.txt"), "a\n").unwrap();
        git(&origin, &["add", "."]);
        git(&origin, &["commit", "-q", "-m", "first"]);
        for (k, v) in [("user.name", "t"), ("user.email", "t@t"), ("commit.gpgsign", "false")] {
            git(&origin, &["config", k, v]);
        }

        let group = new_group();
        let (one, b1) = add_in(&origin, None, Some(&group)).unwrap();
        let (two, _) = add_in(&origin, None, Some(&group)).unwrap();
        let (three, _) = add_in(&origin, None, Some(&group)).unwrap();
        let (alone, _) = add_in(&origin, None, None).unwrap();
        assert_eq!(base_of(&origin, &b1).as_deref(), Some("main"));
        assert_eq!(fanout_list(&origin).len(), 3);
        assert_eq!(siblings(&one).len(), 2);
        assert!(siblings(&alone).is_empty());
        // An untrusted config value that is not a plain branch name is ignored.
        git(&origin, &["config", "branch.agent-4.cozzlebase", "--output=x"]);
        assert_eq!(base_of(&origin, "agent-4"), None);

        // The diff covers commits, uncommitted edits and new files since the base.
        fs::write(one.join("a.txt"), "one\n").unwrap();
        git(&one, &["commit", "-qam", "one"]);
        fs::write(one.join("b.txt"), "b\n").unwrap();
        git(&origin, &["commit", "-q", "--allow-empty", "-m", "later on main"]);
        let text = diff(&one, false).unwrap();
        assert!(text.contains("+one") && text.contains("?? b.txt"), "{text}");
        assert!(diff(&one, true).unwrap().contains("a.txt | 2"));

        // Take: copies the file; refuses a dirty target, escapes and symlinks.
        take(&one, &two, "b.txt").unwrap();
        assert_eq!(fs::read_to_string(two.join("b.txt")).unwrap(), "b\n");
        fs::write(two.join("a.txt"), "mine\n").unwrap();
        assert!(take(&one, &two, "a.txt").is_err());
        assert_eq!(fs::read_to_string(two.join("a.txt")).unwrap(), "mine\n");
        for bad in ["../app/a.txt", "/etc/hosts", ".git/config", "", "missing.txt"] {
            assert!(take(&one, &three, bad).is_err(), "{bad}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", one.join("link")).unwrap();
            assert!(take(&one, &three, "link/hosts").is_err());
            fs::remove_file(one.join("link")).unwrap();
        }
        // An ignored local file (a `.env`) is not shown by plain status but must not be overwritten.
        fs::write(origin.join(".git/info/exclude"), "secret.env\n").unwrap();
        fs::write(one.join("secret.env"), "theirs\n").unwrap();
        fs::write(three.join("secret.env"), "mine\n").unwrap();
        assert!(take(&one, &three, "secret.env").is_err());
        assert_eq!(fs::read_to_string(three.join("secret.env")).unwrap(), "mine\n");
        fs::remove_file(three.join("secret.env")).unwrap();
        take(&one, &three, "secret.env").unwrap();
        for dir in [&one, &three] {
            fs::remove_file(dir.join("secret.env")).unwrap();
        }
        take(&one, &three, "a.txt").unwrap();
        assert_eq!(fs::read_to_string(three.join("a.txt")).unwrap(), "one\n");
        git(&three, &["checkout", "-q", "--", "a.txt"]);

        // Merge one; the clean sibling closes, the dirty one stays.
        git(&one, &["add", "."]);
        git(&one, &["commit", "-qm", "b"]);
        assert_eq!(merge(&one).unwrap(), Merged::Done { branch: b1.clone() });
        assert_eq!(close_merged(&one, &b1), Ok(true));
        assert_eq!(close_other(&three, head(&three).as_deref(), false), Ok(()));
        assert!(close_other(&two, head(&two).as_deref(), false).is_err(), "it has changes");
        assert!(!one.exists() && !three.exists() && two.exists() && alone.exists());
        assert!(origin.join("b.txt").is_file());
        // A folder git cannot read is unknown, not clean.
        assert_eq!(changes(&base), None);
        fs::remove_dir_all(&base).unwrap();
    }
}
