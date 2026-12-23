//! 그래프 탭에서 사용자가 누르는 git 동작.
//!
//! 사용자가 직접 고른 동작이라 보통 git으로 돌린다. 사용자의 훅·자격 증명 도우미가 그대로 돈다
//! (읽기만 하는 상태 조회는 `quiet_git`). 비밀번호 창은 띄우지 않는다: `GIT_TERMINAL_PROMPT=0`이고,
//! 인증이 필요해 실패하면 터미널 탭에서 하라고 알린다.
//! 이름표·입력한 이름 같은 값이 `-`로 시작하면 git이 옵션으로 읽으므로 막는다.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::i18n::{tr, tr_args};
use crate::workspace as ws_git;

/// 명령의 한 조각. 옵션은 코드에 적은 것만, 값은 무엇이든 `-`로 시작하면 거절한다.
enum Part<'a> {
    Opt(&'static str),
    Val(&'a str),
}
use Part::{Opt, Val};

fn build(parts: &[Part]) -> Result<Vec<String>, String> {
    parts
        .iter()
        .map(|p| match p {
            Opt(o) => Ok((*o).to_owned()),
            Val(v) if v.is_empty() || v.starts_with('-') => {
                Err(tr_args("graph.error.dash_arg", &[("name", v)]))
            }
            Val(v) => Ok((*v).to_owned()),
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullMode {
    FfOnly,
    Rebase,
    Merge,
}

impl PullMode {
    pub const ALL: [PullMode; 3] = [PullMode::FfOnly, PullMode::Rebase, PullMode::Merge];

    pub fn label(self) -> &'static str {
        match self {
            PullMode::FfOnly => tr("graph.pull.ff_only"),
            PullMode::Rebase => tr("graph.pull.rebase"),
            PullMode::Merge => tr("graph.pull.merge"),
        }
    }
}

/// 저장소의 `pull.rebase`·`pull.ff` 설정으로 기본 당겨오기 방식을 정한다.
pub fn pull_mode(rebase: &str, ff: &str) -> PullMode {
    match (rebase.trim(), ff.trim()) {
        ("true" | "merges" | "interactive" | "i" | "m", _) => PullMode::Rebase,
        (_, "only") => PullMode::FfOnly,
        _ => PullMode::Merge,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetMode {
    Soft,
    Mixed,
    Hard,
}

/// 하나의 동작이 돌릴 git 인자.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Fetch,
    Pull(PullMode),
    Push,
    /// 따라가는 원격 브랜치가 없을 때: `push -u <원격> <브랜치>`.
    Publish {
        remote: String,
        branch: String,
    },
    ForcePush {
        remote: String,
        branch: String,
    },
    PushRef {
        remote: String,
        name: String,
        tag: bool,
    },
    NewBranch(String),
    BranchAt {
        name: String,
        hash: String,
    },
    TagAt {
        name: String,
        hash: String,
    },
    /// 주석 태그. 편집기를 띄우지 않게 메시지는 태그 이름으로 둔다.
    AnnotatedTagAt {
        name: String,
        hash: String,
    },
    Stash,
    Pop,
    Checkout(String),
    CheckoutDetached(String),
    Track(String),
    CherryPick {
        hash: String,
        merge: bool,
    },
    Revert {
        hash: String,
        merge: bool,
    },
    Reset {
        mode: ResetMode,
        hash: String,
    },
    Merge(String),
    /// A merge of exactly `commit` that shows as the one of `name`. `git_guard::merge_of` makes the `message`.
    MergeCommit {
        commit: String,
        name: String,
        message: String,
    },
    Rebase(String),
    Rename {
        from: String,
        to: String,
    },
    DeleteBranch {
        name: String,
        force: bool,
    },
    DeleteTag(String),
    DeleteRemote {
        remote: String,
        name: String,
        tag: bool,
    },
    SetUpstream {
        branch: String,
        upstream: String,
    },
    /// 치워 둔 변경(`stash@{n}`) 하나를 다룬다.
    StashApply(String),
    StashPop(String),
    StashDrop(String),
    StashBranch {
        name: String,
        stash: String,
    },
    /// 현재 브랜치의 커밋 하나를 지우거나, 부모와 합치거나, 메시지를 고친다(`git rebase -i`).
    Rewrite {
        kind: Rewrite,
        hash: String,
        message: Option<String>,
    },
    RebaseContinue,
    RebaseAbort,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rewrite {
    Drop,
    /// 부모 커밋에 합친다.
    Squash,
    Reword,
}

impl Rewrite {
    fn verb(self) -> &'static str {
        match self {
            Rewrite::Drop => "drop",
            Rewrite::Squash => "squash",
            Rewrite::Reword => "reword",
        }
    }
}

impl Op {
    pub fn args(&self) -> Result<Vec<String>, String> {
        let tag_ref;
        match self {
            Op::Fetch => build(&[Opt("fetch"), Opt("--all"), Opt("--prune"), Opt("--no-recurse-submodules")]),
            Op::Pull(mode) => build(&[
                Opt("pull"),
                Opt(match mode {
                    PullMode::FfOnly => "--ff-only",
                    PullMode::Rebase => "--rebase",
                    PullMode::Merge => "--no-rebase",
                }),
            ]),
            Op::Push => build(&[Opt("push")]),
            Op::Publish { remote, branch } => {
                tag_ref = refspec("heads", branch)?;
                build(&[Opt("push"), Opt("-u"), Val(remote), Val(&tag_ref)])
            }
            Op::ForcePush { remote, branch } => {
                tag_ref = refspec("heads", branch)?;
                build(&[
                    Opt("push"),
                    Opt("--force-with-lease"),
                    Val(remote),
                    Val(&tag_ref),
                ])
            }
            Op::PushRef { remote, name, tag } => {
                tag_ref = refspec(if *tag { "tags" } else { "heads" }, name)?;
                build(&[Opt("push"), Val(remote), Val(&tag_ref)])
            }
            Op::NewBranch(name) => build(&[Opt("switch"), Opt("-c"), Val(name)]),
            Op::BranchAt { name, hash } => build(&[Opt("branch"), Val(name), Val(hash)]),
            Op::TagAt { name, hash } => build(&[Opt("tag"), Val(name), Val(hash)]),
            Op::AnnotatedTagAt { name, hash } => build(&[
                Opt("tag"),
                Opt("-a"),
                Opt("-m"),
                Val(name),
                Val(name),
                Val(hash),
            ]),
            Op::Stash => build(&[Opt("stash"), Opt("push")]),
            Op::Pop => build(&[Opt("stash"), Opt("pop")]),
            Op::Checkout(name) => build(&[Opt("switch"), Val(name)]),
            Op::CheckoutDetached(rev) => build(&[Opt("switch"), Opt("--detach"), Val(rev)]),
            Op::Track(remote_branch) => build(&[Opt("switch"), Opt("--track"), Val(remote_branch)]),
            Op::CherryPick { hash, merge } => {
                let mut parts = vec![Opt("cherry-pick")];
                if *merge {
                    parts.extend([Opt("-m"), Opt("1")]);
                }
                parts.push(Val(hash));
                build(&parts)
            }
            Op::Revert { hash, merge } => {
                let mut parts = vec![Opt("revert"), Opt("--no-edit")];
                if *merge {
                    parts.extend([Opt("-m"), Opt("1")]);
                }
                parts.push(Val(hash));
                build(&parts)
            }
            Op::Reset { mode, hash } => build(&[
                Opt("reset"),
                Opt(match mode {
                    ResetMode::Soft => "--soft",
                    ResetMode::Mixed => "--mixed",
                    ResetMode::Hard => "--hard",
                }),
                Val(hash),
                Opt("--"),
            ]),
            Op::Merge(name) => build(&[Opt("merge"), Opt("--no-edit"), Val(name)]),
            // The message holds the log already, when the config asks for one.
            Op::MergeCommit { commit, message, .. } => {
                build(&[Opt("merge"), Opt("--no-edit"), Opt("--no-log"), Opt("-m"), Val(message), Val(commit)])
            }
            Op::Rebase(name) => build(&[Opt("rebase"), Val(name)]),
            Op::Rename { from, to } => build(&[Opt("branch"), Opt("-m"), Val(from), Val(to)]),
            Op::DeleteBranch { name, force } => build(&[
                Opt("branch"),
                Opt(if *force { "-D" } else { "-d" }),
                Opt("--"),
                Val(name),
            ]),
            Op::DeleteTag(name) => build(&[Opt("tag"), Opt("-d"), Opt("--"), Val(name)]),
            Op::DeleteRemote { remote, name, tag } => {
                check(name)?;
                tag_ref = if *tag {
                    format!("refs/tags/{name}")
                } else {
                    format!("refs/heads/{name}")
                };
                build(&[Opt("push"), Val(remote), Opt("--delete"), Val(&tag_ref)])
            }
            Op::SetUpstream { branch, upstream } => {
                build(&[Opt("branch"), Opt("-u"), Val(upstream), Val(branch)])
            }
            Op::StashApply(stash) => build(&[Opt("stash"), Opt("apply"), Val(stash)]),
            Op::StashPop(stash) => build(&[Opt("stash"), Opt("pop"), Val(stash)]),
            Op::StashDrop(stash) => build(&[Opt("stash"), Opt("drop"), Val(stash)]),
            Op::StashBranch { name, stash } => {
                build(&[Opt("stash"), Opt("branch"), Val(name), Val(stash)])
            }
            // 실제로는 `rewrite`가 기준 커밋을 찾아 돌린다. 여기 것은 확인 칸 덤프용이다.
            Op::Rewrite { kind, hash, .. } => {
                build(&[Opt("rebase"), Opt("-i"), Opt(kind.verb()), Val(hash)])
            }
            Op::RebaseContinue => build(&[Opt("rebase"), Opt("--continue")]),
            Op::RebaseAbort => build(&[Opt("rebase"), Opt("--abort")]),
        }
    }
}

/// 올릴 이름을 `refs/<kind>/<name>:refs/<kind>/<name>`로 못 박는다. `+`(강제)나 `:`(다른 곳에 쓰기·지우기)가
/// 든 이름이 refspec으로 읽히지 않게 막는다.
pub(crate) fn refspec(kind: &str, name: &str) -> Result<String, String> {
    check(name)?;
    if name.starts_with('+') || name.contains(':') {
        return Err(tr_args("graph.error.bad_name", &[("name", &name)]));
    }
    Ok(format!("refs/{kind}/{name}:refs/{kind}/{name}"))
}

fn check(value: &str) -> Result<(), String> {
    build(&[Val(value)]).map(|_| ())
}

/// 사용자의 git으로 돌린다. 성공하면 git이 남긴 첫 줄, 실패하면 오류(인증 문제면 안내를 붙인다).
/// 편집기는 띄우지 않는다(`GIT_EDITOR=true`): 리베이스를 이어 갈 때 등은 git이 쓴 메시지를 그대로 쓴다.
pub fn run(root: &Path, op: &Op) -> Result<String, String> {
    if let Op::Rewrite {
        kind,
        hash,
        message,
    } = op
    {
        crate::git_guard::check(root, op)?;
        return rewrite(root, *kind, hash, message.as_deref());
    }
    if matches!(op, Op::RebaseContinue | Op::RebaseAbort) {
        refresh_index(root);
    }
    let args = crate::git_guard::prepare(root, op)?;
    let output = ws_git::git_at(root)
        .args(crate::git_guard::NO_FOLDER_RENAMES)
        .args(&args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .stdin(Stdio::null())
        .output();
    finish(output)
}

/// What `name` (`refs/…`) holds at a push address. With the transports and the hardening of `quiet_fetch`, unless
/// the repository sets how git connects. Only for a push the user approved, which connects that way too.
pub fn remote_hash(root: &Path, url: &str, name: &str) -> Result<String, String> {
    remote_hash_over(root, url, name, AUTO_TRANSPORTS)
}

fn remote_hash_over(root: &Path, url: &str, name: &str, transports: &[&str]) -> Result<String, String> {
    let mut command = if connects_its_own_way(root) {
        let mut command = ws_git::git_at(root);
        command.env("GIT_TERMINAL_PROMPT", "0");
        command
    } else {
        quiet_remote(root, transports)?
    };
    command.args(build(&[Opt("ls-remote"), Opt("--upload-pack=git-upload-pack"), Val(url), Val(name)])?);
    let output = command.stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    let found = String::from_utf8_lossy(&output.stdout).into_owned();
    finish(Ok(output))?;
    // A pattern also matches the end of longer names.
    let held = found.lines().filter_map(|l| l.split_once('\t')).find(|(_, n)| *n == name);
    held.map(|(hash, _)| hash.to_owned()).ok_or_else(|| format!("the remote has no {name}"))
}

/// Pushes one commit or tag to `name` (`refs/…`) of a remote, and nothing else the config may add. `lease` forces
/// it, while the remote still holds that commit. No commit (`""`) deletes the name.
pub fn push_commit(root: &Path, remote: &str, hash: &str, name: &str, lease: Option<&str>) -> Result<String, String> {
    let spec = format!("{hash}:{name}");
    let lease = lease.map(|old| format!("--force-with-lease={name}:{old}"));
    let mut args = vec!["push".to_owned(), "--no-follow-tags".into(), "--no-recurse-submodules".into()];
    args.extend(lease);
    args.extend(build(&[Val(remote), Val(&spec)])?);
    let output = ws_git::git_at(root)
        .args(&args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output();
    finish(output)
}

/// 내용은 같고 시각만 바뀐 파일의 stat을 인덱스에 새로 적는다. 편집기·포매터가 병합이 쓴 파일을 같은 내용으로
/// 다시 쓰면 `--abort`·`--skip`이 "not uptodate"로 거절한다. 앱의 읽기(`GIT_OPTIONAL_LOCKS=0`)는 인덱스를 고치지 않는다.
pub fn refresh_index(root: &Path) {
    let _ = ws_git::quiet_git(root)
        .args(["update-index", "-q", "--refresh"])
        .stdin(Stdio::null())
        .output();
}

/// 멈춘 리베이스(충돌)를 이어 간다. 충돌을 푼 파일은 먼저 스테이지해야 한다.
// 충돌을 푸는 화면과 테스트가 부른다.
#[allow(dead_code)]
pub fn rebase_continue(root: &Path) -> Result<String, String> {
    run(root, &Op::RebaseContinue)
}

/// 멈춘 리베이스를 그만두고 시작 전으로 돌아간다.
// 충돌을 푸는 화면과 테스트가 부른다.
#[allow(dead_code)]
pub fn rebase_abort(root: &Path) -> Result<String, String> {
    run(root, &Op::RebaseAbort)
}

/// 앱 실행 파일 옆의 `cozzle-cli`.
pub fn cli_path() -> Option<std::path::PathBuf> {
    let name = if cfg!(windows) {
        "cozzle-cli.exe"
    } else {
        "cozzle-cli"
    };
    let path = std::env::current_exe().ok()?.parent()?.join(name);
    path.is_file().then_some(path)
}

/// 읽기만 하는 git 질문. 실패하면 None.
fn ask(root: &Path, args: &[&str]) -> Option<String> {
    let o = ws_git::quiet_git(root).args(args).output().ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_owned())
}

/// 리베이스가 멈춰 있는지(`rebase-merge`·`rebase-apply` 폴더).
pub fn rebasing(root: &Path) -> bool {
    ["rebase-merge", "rebase-apply"].iter().any(|name| {
        ask(root, &["rev-parse", "--git-path", name]).is_some_and(|p| root.join(p).is_dir())
    })
}

/// 고쳐 쓰기 전에 알아낸 것.
#[derive(Clone, Debug, PartialEq)]
pub struct RewritePlan {
    /// 전체 해시.
    pub hash: String,
    /// 리베이스를 시작할 커밋. 맨 처음 커밋까지 가면 None(`--root`).
    pub base: Option<String>,
    /// 원격 브랜치에 이미 들어간 커밋이라 고치면 강제 푸시가 필요하다.
    pub pushed: bool,
    /// 합치기·고치기의 처음 메시지.
    pub message: String,
}

/// 고쳐 쓸 수 있는지 보고 계획을 세운다. 분리된 HEAD, 현재 브랜치에 없는 커밋, 범위 안의 병합 커밋,
/// 멈춘 리베이스는 거절한다. 커밋하지 않은 변경은 `--autostash`가 치워 두었다 되돌린다.
pub fn plan_rewrite(root: &Path, kind: Rewrite, hash: &str) -> Result<RewritePlan, String> {
    check(hash)?;
    if rebasing(root) {
        return Err(tr("graph.reason.rebasing").into());
    }
    if ask(root, &["symbolic-ref", "-q", "HEAD"]).is_none() {
        return Err(tr("graph.reason.detached").into());
    }
    let full = ask(
        root,
        &["rev-parse", "--verify", "-q", &format!("{hash}^{{commit}}")],
    )
    .ok_or_else(|| tr_args("graph.error.bad_name", &[("name", &hash)]))?;
    if !merged(root, &full) {
        return Err(tr("graph.reason.not_on_branch").into());
    }
    let parent = ask(root, &["rev-parse", "--verify", "-q", &format!("{full}^")]);
    let base = match kind {
        Rewrite::Squash => {
            let parent = parent.ok_or_else(|| tr("graph.reason.no_parent").to_owned())?;
            ask(
                root,
                &["rev-parse", "--verify", "-q", &format!("{parent}^")],
            )
        }
        _ => parent,
    };
    let range = base
        .as_ref()
        .map_or_else(|| "HEAD".to_owned(), |b| format!("{b}..HEAD"));
    if ask(root, &["rev-list", "--merges", "--count", &range]).is_none_or(|n| n != "0") {
        return Err(tr("graph.reason.merges").into());
    }
    let pushed = ask(
        root,
        &[
            "for-each-ref",
            "--count=1",
            "--contains",
            &full,
            "refs/remotes",
        ],
    )
    .is_some_and(|t| !t.is_empty());
    let message = match kind {
        Rewrite::Drop => String::new(),
        Rewrite::Reword => message(root, &full).unwrap_or_default(),
        Rewrite::Squash => format!(
            "{}\n\n{}",
            message(root, &format!("{full}^")).unwrap_or_default(),
            message(root, &full).unwrap_or_default()
        ),
    };
    Ok(RewritePlan {
        hash: full,
        base,
        pushed,
        message,
    })
}

// git runs the editor value through a shell.
use crate::sessions::shell_quote;

/// A new temporary folder only the user can look into, for `what`. Fails if there is something with its name.
pub fn private_temp(what: &str) -> std::io::Result<std::path::PathBuf> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("cozzle-{what}-{}-{nanos}", std::process::id()));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir)?;
    Ok(dir)
}

fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(text.as_bytes())
}

/// `git rebase -i`를 편집기 없이 돌린다. 할 일 목록은 `cozzle-cli rebase-todo`가, 메시지는
/// `cozzle-cli rebase-message`가 쓴다. 충돌로 멈추면 오류로 돌려주고 리베이스는 멈춘 채 둔다.
fn rewrite(
    root: &Path,
    kind: Rewrite,
    hash: &str,
    message: Option<&str>,
) -> Result<String, String> {
    rewrite_with(root, kind, hash, message, cli_path())
}

fn rewrite_with(
    root: &Path,
    kind: Rewrite,
    hash: &str,
    message: Option<&str>,
    cli: Option<std::path::PathBuf>,
) -> Result<String, String> {
    // The rewrite runs this app as git's editor, which a server cannot reach.
    if crate::remote::locate(root).is_some() {
        return Err(tr("remote.unsupported").into());
    }
    let plan = plan_rewrite(root, kind, hash)?;
    if kind != Rewrite::Drop && message.is_none_or(|m| m.trim().is_empty()) {
        return Err(tr("graph.error.message_empty").into());
    }
    let cli = cli.ok_or_else(|| tr("graph.error.no_cli").to_owned())?;
    let cli = shell_quote(&cli.to_string_lossy());
    let failed = |e: std::io::Error| tr_args("graph.error.git_failed", &[("error", &e)]);
    let dir = private_temp("rebase").map_err(failed)?;
    let result = (|| {
        let (plan_file, message_file) = (dir.join("plan"), dir.join("message"));
        write_private(&plan_file, &format!("{} {}\n", kind.verb(), plan.hash)).map_err(failed)?;
        let mut command = crate::background::command("git");
        command
            .arg("-C")
            .arg(root)
            .args(crate::git_guard::NO_FOLDER_RENAMES)
            .args(["rebase", "-i", "--autostash", "--no-autosquash"])
            .arg(plan.base.as_deref().unwrap_or("--root"))
            .env("GIT_SEQUENCE_EDITOR", format!("{cli} rebase-todo"))
            .env("GIT_EDITOR", format!("{cli} rebase-message"))
            .env(crate::rebase_todo::PLAN_ENV, &plan_file)
            .env_remove(crate::rebase_todo::MESSAGE_ENV)
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null());
        if let Some(message) = message.filter(|_| kind != Rewrite::Drop) {
            write_private(&message_file, &format!("{}\n", message.trim_end())).map_err(failed)?;
            command.env(crate::rebase_todo::MESSAGE_ENV, &message_file);
        }
        finish(command.output())
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// git이 끝난 결과를 `run`과 같은 꼴로 바꾼다.
pub(crate) fn finish(output: std::io::Result<std::process::Output>) -> Result<String, String> {
    let output = output.map_err(|e| tr_args("graph.error.git_failed", &[("error", &e)]))?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).trim().to_owned();
    let (out, err) = (text(&output.stdout), text(&output.stderr));
    if output.status.success() {
        return Ok(out
            .lines()
            .chain(err.lines())
            .next()
            .unwrap_or("")
            .to_owned());
    }
    let mut error = if err.is_empty() { out } else { err };
    if needs_auth(&error) {
        error = format!("{error}\n{}", tr("graph.error.auth"));
    }
    Err(error)
}

/// 가져오기를 다시 하기 전에 기다리는 시간. 탭을 빠르게 오가도 가져오기가 줄줄이 돌지 않게 한다.
pub const FETCH_GAP: Duration = Duration::from_secs(15);

/// 그래프가 보일 때 저절로 가져올 차례인지. 다른 동작이 돌거나 확인 칸이 열려 있으면(`blocked`),
/// 또는 마지막 가져오기를 시작한 지 `FETCH_GAP`이 안 지났으면 건너뛴다.
pub fn fetch_due(last: Option<Instant>, now: Instant, blocked: bool) -> bool {
    !blocked && last.is_none_or(|t| now.saturating_duration_since(t) >= FETCH_GAP)
}

impl Op {
    /// 원격과 주고받아야 하는 동작. 앞선 가져오기가 실패하면(오프라인·인증) 돌리지 않는다.
    pub fn needs_remote(&self) -> bool {
        matches!(
            self,
            Op::Fetch
                | Op::Pull(_)
                | Op::Push
                | Op::Publish { .. }
                | Op::ForcePush { .. }
                | Op::PushRef { .. }
                | Op::DeleteRemote { .. }
        )
    }

    /// Actions that fetch before they run: only those that talk to the remote anyway. Local actions
    /// skip it so they do not wait on the network and act on the refs the user saw. Fetch itself and
    /// force push are left out: fetching before a force push moves the remote-tracking branch, and
    /// `--force-with-lease` could then no longer protect commits pushed by someone else.
    pub fn fetch_first(&self) -> bool {
        self.needs_remote() && !matches!(self, Op::Fetch | Op::ForcePush { .. })
    }
}

/// What a repository may say about its connections: nothing that changes where data goes or who is trusted.
fn is_harmless(key: &str) -> bool {
    let (section, rest) = key.split_once('.').unwrap_or((key, ""));
    let name = rest.rsplit('.').next().unwrap_or(rest);
    // A name that is no text could not be set back to the user's own value.
    let is_text = !key.contains(char::REPLACEMENT_CHARACTER);
    match section {
        "http" => matches!(
            name,
            "postbuffer" | "lowspeedlimit" | "lowspeedtime" | "maxrequests" | "minsessions" | "version"
        ),
        // `fetch_overrides` puts the user's helpers back instead.
        "credential" => is_text && matches!(name, "helper" | "username" | "usehttppath"),
        "remote" => !name.starts_with("proxy"),
        // A group: git would fetch its members without the options given here.
        "remotes" => false,
        "fetch" | "transfer" => name != "bundleuri",
        _ => true,
    }
}

/// `git config --show-scope -z` output as (scope, key, value).
fn scoped(config: &str) -> Vec<(&str, &str, &str)> {
    let mut parts = config.split_terminator('\0');
    let mut entries = Vec::new();
    while let (Some(scope), Some(entry)) = (parts.next(), parts.next()) {
        let (key, value) = entry.split_once('\n').unwrap_or((entry, ""));
        entries.push((scope, key, value));
    }
    entries
}

/// The first setting of the repository itself that changes how git connects, without the address in it.
fn own_connection(config: &str) -> Option<String> {
    let (_, key, _) = scoped(config)
        .into_iter()
        .find(|(scope, key, _)| matches!(*scope, "local" | "worktree") && !is_harmless(key))?;
    let (section, rest) = key.split_once('.')?;
    Some(format!("{section}.{}", rest.rsplit('.').next().unwrap_or(rest)))
}

fn remote_config(root: &Path) -> Result<String, String> {
    let found = ws_git::quiet_git(root)
        .args(["config", "--show-scope", "-z", "--list"])
        .output()
        .map_err(|e| e.to_string())?;
    // It could hide a setting that has to be turned off.
    if !found.status.success() {
        return Err(format!("git could not read its config: {}", String::from_utf8_lossy(&found.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&found.stdout).into_owned())
}

/// Whether the repository has connection settings of its own, so that only git the user starts may use them.
pub fn connects_its_own_way(root: &Path) -> bool {
    remote_config(root).is_ok_and(|config| own_connection(&config).is_some())
}

/// 사용자가 누르지 않아도 도는 가져오기(그래프가 보일 때, 동작 앞). `quiet_git` 위에서 돌려 훅·fsmonitor 등이
/// 꺼진 채로, 원격과 이야기하는 데 필요한 것만 다시 연다. 원격이 없으면 아무것도 하지 않는다.
pub fn quiet_fetch(root: &Path) -> Result<(), String> {
    quiet_fetch_over(root, AUTO_TRANSPORTS)
}

/// 저절로 도는 가져오기가 쓰는 전송. `git://`은 `core.gitProxy`로 명령을 돌릴 수 있고
/// `file`·`ext`는 저장소 설정이 가리키는 로컬 경로·명령을 따라가므로 열지 않는다.
const AUTO_TRANSPORTS: &[&str] = &["https", "ssh"];

/// `quiet_git` that may talk to a remote over `transports`, with nothing the repository's config could run.
fn quiet_remote(root: &Path, transports: &[&str]) -> Result<Command, String> {
    let config = remote_config(root)?;
    // The user's credentials would go over a connection that the repository chose.
    if let Some(key) = own_connection(&config) {
        return Err(tr_args("graph.error.own_connection", &[("key", &key)]));
    }
    let mut command = ws_git::quiet_git(root);
    // Wins over every `protocol.<name>.allow`.
    command.env("GIT_ALLOW_PROTOCOL", transports.join(":"));
    for pair in fetch_overrides(&config) {
        command.arg("-c").arg(pair);
    }
    Ok(command)
}

fn quiet_fetch_over(root: &Path, transports: &[&str]) -> Result<(), String> {
    let remotes = ws_git::quiet_git(root)
        .arg("remote")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let remotes: Vec<&str> = remotes
        .lines()
        .filter(|r| !r.is_empty() && !r.starts_with('-'))
        .collect();
    if remotes.is_empty() {
        return Ok(());
    }
    // 원격마다 따로 가져온다. `remote.<이름>.uploadpack`은 여러 값이 쌓이고 git이 첫 값(저장소 것)을 쓰므로
    // `-c`로는 못 이긴다. 명령줄의 `--upload-pack`은 설정을 이긴다.
    let mut first_error = None;
    for remote in remotes {
        let mut command = quiet_remote(root, transports)?;
        command
            .args([
                "fetch",
                "--prune",
                "--no-recurse-submodules",
                "--quiet",
                "--upload-pack=git-upload-pack",
                remote,
            ])
            .stdin(Stdio::null());
        if let Err(error) = finish(command.output()) {
            first_error.get_or_insert(error);
        }
    }
    first_error.map_or(Ok(()), Err)
}

/// The `-c` values for a fetch: programs the repository names are left out, and the user's own (global, system
/// or built into git), which `quiet_git` turned off, come back in the same order.
fn fetch_overrides(config: &str) -> Vec<String> {
    let entries = scoped(config);
    let trusted = |scope: &str| !matches!(scope, "local" | "worktree" | "command");
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let is_program = |key: &&str| {
        matches!(*key, "core.sshcommand" | "core.askpass") || key.starts_with("credential.") && key.ends_with(".helper")
    };
    let keys = ["credential.helper", "core.sshcommand", "core.askpass"];
    for key in keys.into_iter().chain(entries.iter().map(|e| e.1).filter(is_program)) {
        if !seen.insert(key) {
            continue;
        }
        let mine: Vec<&str> = entries
            .iter()
            .filter(|(scope, k, _)| *k == key && trusted(scope))
            .map(|(_, _, v)| *v)
            .collect();
        if key.starts_with("credential.") {
            // 여러 값이 쌓이는 키라 빈 값으로 목록을 비운 뒤 사용자 것만 다시 쌓는다.
            out.push(format!("{key}="));
            out.extend(mine.iter().map(|v| format!("{key}={v}")));
        } else {
            // 하나만 쓰는 키는 마지막 값이 이긴다. 비우면 ssh를 못 찾으므로 기본값을 둔다.
            let default = if key == "core.sshcommand" { "ssh" } else { "" };
            out.push(format!("{key}={}", mine.last().copied().unwrap_or(default)));
        }
    }
    out
}

fn needs_auth(error: &str) -> bool {
    let e = error.to_lowercase();
    [
        "terminal prompts disabled",
        "could not read username",
        "could not read password",
        "authentication failed",
        "permission denied (publickey",
    ]
    .iter()
    .any(|s| e.contains(s))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameKind {
    Branch,
    Tag,
}

/// 새 이름이 git 참조 이름으로 쓸 수 있는지 `git check-ref-format`으로 본다.
pub fn check_name(root: &Path, name: &str, kind: NameKind) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(tr("graph.error.name_empty").into());
    }
    check(name)?;
    let mut command = ws_git::quiet_git(root);
    command.arg("check-ref-format");
    match kind {
        NameKind::Branch => command.args(["--branch", name]),
        NameKind::Tag => command.arg(format!("refs/tags/{name}")),
    };
    match command.output() {
        Ok(o) if o.status.success() => Ok(()),
        _ => Err(tr_args("graph.error.bad_name", &[("name", &name)])),
    }
}

/// 툴바가 보일 저장소 상태. 읽기만 하므로 `quiet_git`으로 묻는다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// 체크아웃한 브랜치. 브랜치 없이 커밋을 체크아웃했으면 None.
    pub branch: Option<String>,
    /// The checked-out commit.
    pub head: Option<String>,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub stashes: usize,
    /// 커밋하지 않은 추적 파일 변경이 있다.
    pub dirty: bool,
    pub pull: Option<PullMode>,
    /// 새 브랜치를 올릴 원격(origin, 없으면 첫 원격).
    pub remote: Option<String>,
    /// The code host repository `origin` points to, for web links. None for plain git.
    pub hosting: Option<crate::forge::Slug>,
    /// 리베이스가 충돌로 멈춰 있다.
    pub rebasing: bool,
}

pub fn status(root: &Path) -> Status {
    let read = |args: &[&str]| -> Option<String> {
        let o = ws_git::quiet_git(root).args(args).output().ok()?;
        o.status
            .success()
            .then(|| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    let branch = read(&["symbolic-ref", "--short", "-q", "HEAD"]).filter(|b| !b.is_empty());
    let upstream = branch
        .as_ref()
        .and_then(|_| read(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"]))
        .filter(|u| !u.is_empty());
    let (ahead, behind) = upstream
        .as_ref()
        .and_then(|_| read(&["rev-list", "--left-right", "--count", "HEAD...@{u}"]))
        .and_then(|t| {
            let mut n = t.split_whitespace().map(|x| x.parse().unwrap_or(0));
            Some((n.next()?, n.next()?))
        })
        .unwrap_or((0, 0));
    let remotes: Vec<String> = read(&["remote"])
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    let remote = remotes
        .iter()
        .find(|r| *r == "origin")
        .or(remotes.first())
        .cloned();
    let hosting = remotes
        .iter()
        .any(|r| r == "origin")
        .then(|| read(&["remote", "get-url", "origin"]))
        .flatten()
        .and_then(|u| crate::forge::parse_remote(&u));
    Status {
        head: read(&["rev-parse", "--verify", "-q", "HEAD"]).filter(|h| !h.is_empty()),
        upstream,
        ahead,
        behind,
        stashes: read(&["stash", "list"]).map_or(0, |t| t.lines().count()),
        dirty: read(&["status", "--porcelain", "--untracked-files=no", "--ignore-submodules=dirty"])
            .is_some_and(|t| !t.is_empty()),
        pull: Some(pull_mode(
            &read(&["config", "--get", "pull.rebase"]).unwrap_or_default(),
            &read(&["config", "--get", "pull.ff"]).unwrap_or_default(),
        )),
        remote,
        hosting,
        branch,
        rebasing: rebasing(root),
    }
}

/// 이 커밋이 지금 체크아웃한 커밋에 이미 들어 있는지(브랜치를 지워도 커밋이 남는지).
pub fn merged(root: &Path, name: &str) -> bool {
    !name.starts_with('-')
        && ws_git::quiet_git(root)
            .args(["merge-base", "--is-ancestor", name, "HEAD"])
            .status()
            .is_ok_and(|s| s.success())
    // ponytail: 지금 체크아웃한 커밋 기준. 다른 브랜치에만 합쳐진 경우도 "안 합쳐짐"으로 본다.
}

/// 커밋 전체 메시지.
pub fn message(root: &Path, hash: &str) -> Option<String> {
    if hash.starts_with('-') {
        return None;
    }
    let o = ws_git::quiet_git(root)
        .args(["log", "-1", "--format=%B", hash])
        .output()
        .ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn args(op: Op) -> Vec<String> {
        op.args().unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn a_private_folder_is_the_users_alone() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = super::private_temp("test").unwrap();
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn builds_arguments() {
        assert_eq!(
            args(Op::AnnotatedTagAt {
                name: "v1".into(),
                hash: "abc".into(),
            }),
            ["tag", "-a", "-m", "v1", "v1", "abc"]
        );
        assert!(
            Op::AnnotatedTagAt {
                name: "-f".into(),
                hash: "abc".into(),
            }
            .args()
            .is_err()
        );
        assert_eq!(args(Op::Pull(PullMode::FfOnly)), ["pull", "--ff-only"]);
        assert_eq!(args(Op::Pull(PullMode::Merge)), ["pull", "--no-rebase"]);
        assert_eq!(
            args(Op::Publish {
                remote: "origin".into(),
                branch: "feat/x".into()
            }),
            [
                "push",
                "-u",
                "origin",
                "refs/heads/feat/x:refs/heads/feat/x"
            ]
        );
        assert_eq!(
            args(Op::ForcePush {
                remote: "origin".into(),
                branch: "main".into()
            }),
            [
                "push",
                "--force-with-lease",
                "origin",
                "refs/heads/main:refs/heads/main"
            ]
        );
        assert_eq!(
            args(Op::Reset {
                mode: ResetMode::Hard,
                hash: "abc".into()
            }),
            ["reset", "--hard", "abc", "--"]
        );
        assert_eq!(
            args(Op::Revert {
                hash: "abc".into(),
                merge: true
            }),
            ["revert", "--no-edit", "-m", "1", "abc"]
        );
        assert_eq!(
            args(Op::DeleteBranch {
                name: "old".into(),
                force: true
            }),
            ["branch", "-D", "--", "old"]
        );
        assert_eq!(
            args(Op::DeleteRemote {
                remote: "origin".into(),
                name: "v1".into(),
                tag: true
            }),
            ["push", "origin", "--delete", "refs/tags/v1"]
        );
        assert_eq!(
            args(Op::PushRef {
                remote: "origin".into(),
                name: "v1".into(),
                tag: true
            }),
            ["push", "origin", "refs/tags/v1:refs/tags/v1"]
        );
    }

    #[test]
    fn refuses_refspec_tricks() {
        for name in ["+main", "main:other", ":main"] {
            assert!(
                Op::Publish {
                    remote: "origin".into(),
                    branch: name.into()
                }
                .args()
                .is_err()
            );
            assert!(
                Op::PushRef {
                    remote: "origin".into(),
                    name: name.into(),
                    tag: false
                }
                .args()
                .is_err()
            );
            assert!(
                Op::ForcePush {
                    remote: "origin".into(),
                    branch: name.into()
                }
                .args()
                .is_err()
            );
        }
    }

    #[test]
    fn refuses_values_that_look_like_options() {
        for op in [
            Op::Checkout("--orphan".into()),
            Op::NewBranch("-f".into()),
            Op::Merge("--abort".into()),
            Op::Publish {
                remote: "--mirror".into(),
                branch: "x".into(),
            },
            Op::DeleteRemote {
                remote: "origin".into(),
                name: "-x".into(),
                tag: false,
            },
            Op::TagAt {
                name: "".into(),
                hash: "abc".into(),
            },
        ] {
            assert!(op.args().is_err(), "{op:?}");
        }
    }

    #[test]
    fn reads_pull_config() {
        assert_eq!(pull_mode("true", ""), PullMode::Rebase);
        assert_eq!(pull_mode("merges\n", "only"), PullMode::Rebase);
        assert_eq!(pull_mode("false", "only"), PullMode::FfOnly);
        assert_eq!(pull_mode("", ""), PullMode::Merge);
    }

    #[test]
    fn checks_ref_names_with_git() {
        let dir = std::env::temp_dir();
        assert!(check_name(&dir, "feature/login", NameKind::Branch).is_ok());
        assert!(check_name(&dir, "v1.0", NameKind::Tag).is_ok());
        for bad in ["", "-x", "a..b", "a b", "end.lock", "x~1", "a:b"] {
            assert!(check_name(&dir, bad, NameKind::Branch).is_err(), "{bad}");
        }
        assert!(check_name(&dir, "a..b", NameKind::Tag).is_err());
    }

    #[test]
    fn spots_auth_errors() {
        assert!(needs_auth(
            "fatal: could not read Username for 'https://example.com': terminal prompts disabled"
        ));
        assert!(!needs_auth("error: failed to push some refs"));
    }

    #[test]
    fn debounces_fetch() {
        let now = Instant::now();
        assert!(fetch_due(None, now, false));
        assert!(!fetch_due(None, now, true));
        assert!(!fetch_due(Some(now), now + Duration::from_secs(14), false));
        assert!(fetch_due(Some(now), now + FETCH_GAP, false));
        // 시계가 거꾸로 가도 터지지 않고 기다린다.
        assert!(!fetch_due(Some(now + Duration::from_secs(5)), now, false));
    }

    #[test]
    fn remote_actions_need_a_fetch() {
        let remote = [
            Op::Pull(PullMode::Merge),
            Op::Push,
            Op::Publish {
                remote: "o".into(),
                branch: "b".into(),
            },
            Op::PushRef {
                remote: "o".into(),
                name: "v1".into(),
                tag: true,
            },
            Op::DeleteRemote {
                remote: "o".into(),
                name: "b".into(),
                tag: false,
            },
        ];
        for op in &remote {
            assert!(op.needs_remote() && op.fetch_first(), "{op:?}");
        }
        let local = [
            Op::NewBranch("b".into()),
            Op::Stash,
            Op::Pop,
            Op::Checkout("b".into()),
            Op::Track("o/b".into()),
            Op::TagAt {
                name: "v".into(),
                hash: "h".into(),
            },
            Op::DeleteTag("v".into()),
            Op::Merge("b".into()),
            Op::Rebase("b".into()),
            Op::Reset {
                mode: ResetMode::Hard,
                hash: "h".into(),
            },
            Op::SetUpstream {
                branch: "b".into(),
                upstream: "o/b".into(),
            },
        ];
        for op in &local {
            assert!(!op.needs_remote() && !op.fetch_first(), "{op:?}");
        }
        let force = Op::ForcePush {
            remote: "o".into(),
            branch: "b".into(),
        };
        assert!(force.needs_remote() && !force.fetch_first());
        assert!(!Op::Fetch.fetch_first());
    }

    #[test]
    fn a_remote_name_is_read_and_deleted_only_as_it_was() {
        let repo = crate::app::test_ui::Repo::new("ops-remote-hash");
        repo.commit("a.txt", "one\n", "first");
        let run = |args: &[&str]| repo.git_ok(args).unwrap_or_else(|| panic!("{args:?}"));
        let (url, name) = (run(&["remote", "get-url", "origin"]), "refs/tags/v1");
        run(&["push", "-q", "origin", "HEAD:refs/tags/v1", "HEAD:refs/heads/refs/tags/v1"]);
        let read = |name: &str, transports: &[&str]| remote_hash_over(&repo.work, &url, name, transports);
        let held = read(name, &["file"]).expect("reads");
        assert_eq!(held, run(&["rev-parse", "HEAD"]));
        assert!(read("refs/tags/v2", &["file"]).is_err());
        assert!(read(name, AUTO_TRANSPORTS).is_err(), "a local path is not opened by itself");
        run(&["config", "http.proxy", "http://127.0.0.1:9"]);
        assert_eq!(read(name, AUTO_TRANSPORTS), Ok(held.clone()), "the approved push connects that way too");
        run(&["config", "--unset", "http.proxy"]);
        // Git refuses to push to a name that fits two.
        run(&["push", "-q", "origin", ":refs/heads/refs/tags/v1"]);
        repo.commit("a.txt", "two\n", "second");
        run(&["push", "-q", "-f", "origin", "HEAD:refs/tags/v1"]);
        assert!(push_commit(&repo.work, "origin", "", name, Some(&held)).is_err(), "it moved");
        let held = read(name, &["file"]).expect("reads");
        push_commit(&repo.work, "origin", "", name, Some(&held)).expect("deletes");
        assert!(read(name, &["file"]).is_err());
    }

    #[test]
    fn overrides_keep_only_user_commands() {
        let config = "command\0credential.helper\n\0unknown\0credential.helper\nosxkeychain\0\
            local\0credential.helper\n!evil\0local\0credential.https://x.helper\n!evil\0\
            local\0core.sshcommand\ntouch x\0local\0core.askpass\ntouch y\0\
            global\0core.askpass\nmine\0";
        let out = fetch_overrides(config);
        let has = |s: &str| out.iter().any(|o| o == s);
        assert!(has("credential.helper=") && has("credential.helper=osxkeychain"));
        assert!(has("credential.https://x.helper="));
        assert!(has("core.sshcommand=ssh") && has("core.askpass=mine"));
        assert!(
            !out.iter()
                .any(|o| o.contains("evil") || o.contains("touch"))
        );
    }

    #[test]
    fn only_the_repositorys_own_connection_settings_stop_a_fetch() {
        let own = |scope: &str, key: &str| own_connection(&format!("{scope}\0{key}\nx\0"));
        for (key, shown) in [
            ("http.proxy", "http.proxy"),
            ("http.sslverify", "http.sslverify"),
            ("http.https://user:secret@x.y/.sslcainfo", "http.sslcainfo"),
            ("http.curloptresolve", "http.curloptresolve"),
            ("http.cookiefile", "http.cookiefile"),
            ("remote.origin.proxy", "remote.proxy"),
            ("remote.a.b.proxyauthmethod", "remote.proxyauthmethod"),
            ("remotes.origin", "remotes.origin"),
            ("credential.uihelper", "credential.uihelper"),
            ("credential.https://x.protectprotocol", "credential.protectprotocol"),
            ("fetch.bundleuri", "fetch.bundleuri"),
            ("credential.https://\u{fffd}.helper", "credential.helper"),
        ] {
            for scope in ["local", "worktree"] {
                assert_eq!(own(scope, key).as_deref(), Some(shown), "{key}");
            }
            // The user's company proxy and certificates stay.
            for scope in ["system", "global", "unknown", "command"] {
                assert_eq!(own(scope, key), None, "{key}");
            }
        }
        for key in ["http.postbuffer", "http.https://x/.lowspeedtime", "credential.helper", "credential.https://x.username", "core.askpass", "remote.origin.url", "fetch.prune", "user.name"] {
            assert_eq!(own("local", key), None, "{key}");
        }
    }

    /// Listens where the repository's proxy would be: an automatic fetch does not go there.
    #[test]
    fn an_automatic_fetch_does_not_use_the_repositorys_proxy() {
        let (base, work) = scratch("own-proxy");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listens");
        let address = listener.local_addr().expect("an address");
        let proxy = format!("http://{address}");
        // Hangs up on whoever comes, so that git would not wait. Ends at the test's own word.
        let visitors = std::thread::spawn(move || {
            use std::io::Read as _;
            let is_git = |stream: std::io::Result<std::net::TcpStream>| {
                let mut word = [0; 4];
                stream.and_then(|mut s| s.read_exact(&mut word)).is_err() || &word != b"done"
            };
            listener.incoming().map(is_git).take_while(|git| *git).count()
        });
        git(&work, &["remote", "set-url", "origin", "https://git.example.invalid/a.git"]);
        for (key, value) in [("http.proxy", &proxy), ("remote.origin.proxy", &proxy), ("http.https://git.example.invalid/.proxy", &proxy)] {
            git(&work, &["config", key, value]);
            assert!(connects_its_own_way(&work));
            let name = format!("{}.proxy", key.split('.').next().expect("a section"));
            let error = quiet_fetch(&work).expect_err("stops");
            assert_eq!(error, tr_args("graph.error.own_connection", &[("key", &name)]));
            git(&work, &["config", "--unset", key]);
        }
        assert!(!connects_its_own_way(&work));
        use std::io::Write as _;
        std::net::TcpStream::connect(address).and_then(|mut s| s.write_all(b"done")).expect("connects");
        assert_eq!(visitors.join().expect("counts"), 0, "nothing connected");
        let _ = std::fs::remove_dir_all(&base);
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "init.defaultBranch=main",
            ])
            .args(args)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    /// 메뉴의 태그·브랜치 동작을 임시 저장소와 로컬 bare 원격에서 끝까지 돌린다.
    #[test]
    fn menu_ops_round_trip_to_a_bare_remote() {
        let base = std::env::temp_dir().join(format!("cozzle-menu-ops-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (bare, work) = (base.join("remote.git"), base.join("work"));
        for d in [&bare, &work] {
            std::fs::create_dir_all(d).unwrap();
        }
        git(&bare, &["init", "-q", "--bare"]);
        git(&work, &["init", "-q"]);
        // `run`은 사용자 git 설정을 쓰므로 작성자를 저장소에 적어 둔다.
        git(&work, &["config", "user.name", "t"]);
        git(&work, &["config", "user.email", "t@t"]);
        git(&work, &["commit", "-q", "--allow-empty", "-m", "first"]);
        git(&work, &["remote", "add", "origin", bare.to_str().unwrap()]);
        let ok = |op: Op| run(&work, &op).unwrap_or_else(|e| panic!("{op:?}: {e}"));
        let has = |dir: &Path, r: &str| {
            Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(["rev-parse", "-q", "--verify", r])
                .output()
                .unwrap()
                .status
                .success()
        };
        let kind = |r: &str| {
            let o = Command::new("git")
                .arg("-C")
                .arg(&work)
                .args(["cat-file", "-t", r])
                .output()
                .unwrap();
            String::from_utf8_lossy(&o.stdout).trim().to_owned()
        };

        ok(Op::AnnotatedTagAt {
            name: "v1".into(),
            hash: "HEAD".into(),
        });
        assert_eq!(kind("refs/tags/v1"), "tag");
        ok(Op::TagAt {
            name: "light".into(),
            hash: "HEAD".into(),
        });
        assert_eq!(kind("refs/tags/light"), "commit");
        ok(Op::PushRef {
            remote: "origin".into(),
            name: "v1".into(),
            tag: true,
        });
        assert!(has(&bare, "refs/tags/v1"));

        // 체크아웃하지 않은 브랜치도 올리면서 따라가게 한다.
        ok(Op::BranchAt {
            name: "side".into(),
            hash: "HEAD".into(),
        });
        ok(Op::Publish {
            remote: "origin".into(),
            branch: "side".into(),
        });
        assert!(has(&bare, "refs/heads/side"));
        let o = Command::new("git")
            .arg("-C")
            .arg(&work)
            .args(["config", "branch.side.merge"])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "refs/heads/side");

        ok(Op::DeleteRemote {
            remote: "origin".into(),
            name: "v1".into(),
            tag: true,
        });
        assert!(!has(&bare, "refs/tags/v1"));
        ok(Op::DeleteRemote {
            remote: "origin".into(),
            name: "side".into(),
            tag: false,
        });
        assert!(!has(&bare, "refs/heads/side"));
        let _ = std::fs::remove_dir_all(&base);
    }

    fn out(dir: &Path, args: &[&str]) -> String {
        let o = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout).trim().to_owned()
    }

    /// 임시 저장소와 로컬 bare 원격. 작성자·서명 설정은 저장소에 적어 사용자 설정과 무관하게 돈다.
    fn scratch(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let base = std::env::temp_dir().join(format!("cozzle-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (bare, work) = (base.join("remote.git"), base.join("work"));
        for d in [&bare, &work] {
            std::fs::create_dir_all(d).unwrap();
        }
        git(&bare, &["init", "-q", "--bare"]);
        git(&work, &["init", "-q"]);
        for (k, v) in [
            ("user.name", "t"),
            ("user.email", "t@t"),
            ("commit.gpgsign", "false"),
        ] {
            git(&work, &["config", k, v]);
        }
        git(&work, &["remote", "add", "origin", bare.to_str().unwrap()]);
        (base, work)
    }

    fn commit_file(work: &Path, file: &str, text: &str, message: &str) {
        std::fs::write(work.join(file), text).unwrap();
        git(work, &["add", file]);
        git(work, &["commit", "-q", "-m", message]);
    }

    fn subjects(work: &Path) -> Vec<String> {
        out(work, &["log", "--format=%s"])
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// The cozzle-cli of this build: in the first folder above the test executable that has one.
    /// Cargo puts test executables in `target/<profile>/deps/`, deeper under `target/<profile>/build/`
    /// with the newer layout, or in a separate build dir (`CARGO_BUILD_BUILD_DIR`); the binaries
    /// then stay in the target dir.
    fn test_cli() -> Option<std::path::PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let name = format!("cozzle-cli{}", std::env::consts::EXE_SUFFIX);
        let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
        let target = std::env::var_os("CARGO_TARGET_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("target"));
        let cli = exe
            .ancestors()
            .skip(1)
            .map(|dir| dir.join(&name))
            .chain([target.join(profile).join(&name)])
            .find(|p| p.is_file());
        assert!(cli.is_some(), "cargo build first: no {name} above {}", exe.display());
        cli
    }

    /// 합치기(메시지 합침)·메시지 고치기·지우기를 편집기 없이 하고, 거절할 것은 거절한다.
    #[test]
    fn rewrites_commits_without_an_editor() {
        let (base, work) = scratch("rewrite");
        commit_file(&work, "a.txt", "1\n", "a");
        commit_file(&work, "b.txt", "2\n", "b");
        git(&work, &["push", "-q", "-u", "origin", "main"]);
        commit_file(&work, "c.txt", "3\n", "c");
        commit_file(&work, "d.txt", "4\n", "d");
        let rewrite = |kind, rev: &str, message: Option<&str>| {
            rewrite_with(
                &work,
                kind,
                &out(&work, &["rev-parse", rev]),
                message,
                test_cli(),
            )
        };

        // 이미 올린 커밋은 강제 푸시가 필요하다고 알린다.
        assert!(plan_rewrite(&work, Rewrite::Drop, "HEAD~2").unwrap().pushed);
        let plan = plan_rewrite(&work, Rewrite::Squash, "HEAD").unwrap();
        assert!(!plan.pushed);
        assert_eq!(plan.message, "c\n\nd");
        // 맨 처음 커밋은 합칠 부모가 없다.
        assert!(plan_rewrite(&work, Rewrite::Squash, "HEAD~3").is_err());
        assert!(rewrite(Rewrite::Squash, "HEAD", Some("  ")).is_err());

        rewrite(Rewrite::Squash, "HEAD", Some("c+d\n\nbody")).unwrap();
        assert_eq!(subjects(&work), ["c+d", "b", "a"]);
        assert_eq!(out(&work, &["log", "-1", "--format=%B"]), "c+d\n\nbody");
        assert!(work.join("d.txt").exists());

        rewrite(Rewrite::Reword, "HEAD~1", Some("b2")).unwrap();
        assert_eq!(subjects(&work), ["c+d", "b2", "a"]);

        // 커밋하지 않은 변경은 치워 두었다 되돌린다.
        std::fs::write(work.join("a.txt"), "dirty\n").unwrap();
        rewrite(Rewrite::Drop, "HEAD~1", None).unwrap();
        assert_eq!(subjects(&work), ["c+d", "a"]);
        assert!(!work.join("b.txt").exists());
        assert_eq!(
            std::fs::read_to_string(work.join("a.txt")).unwrap(),
            "dirty\n"
        );
        git(&work, &["checkout", "-q", "--", "a.txt"]);

        // 분리된 HEAD, 다른 브랜치의 커밋, 범위 안의 병합 커밋은 거절한다.
        git(&work, &["switch", "-q", "--detach", "HEAD"]);
        assert_eq!(
            plan_rewrite(&work, Rewrite::Drop, "HEAD"),
            Err(tr("graph.reason.detached").into())
        );
        git(&work, &["switch", "-q", "-c", "side"]);
        commit_file(&work, "s.txt", "s\n", "s");
        git(&work, &["switch", "-q", "main"]);
        assert_eq!(
            plan_rewrite(&work, Rewrite::Drop, "side"),
            Err(tr("graph.reason.not_on_branch").into())
        );
        git(&work, &["merge", "-q", "--no-ff", "-m", "m", "side"]);
        assert_eq!(
            plan_rewrite(&work, Rewrite::Drop, "HEAD~1"),
            Err(tr("graph.reason.merges").into())
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    /// 지운 커밋 뒤 커밋이 충돌하면 리베이스가 멈추고, 그만두면 처음으로 돌아간다.
    #[test]
    fn rewrite_conflict_stops_and_aborts() {
        let (base, work) = scratch("rewrite-conflict");
        commit_file(&work, "f.txt", "1\n", "one");
        commit_file(&work, "f.txt", "2\n", "two");
        commit_file(&work, "f.txt", "3\n", "three");
        let head = out(&work, &["rev-parse", "HEAD"]);
        let two = out(&work, &["rev-parse", "HEAD~1"]);
        assert!(!rebasing(&work));
        assert!(rewrite_with(&work, Rewrite::Drop, &two, None, test_cli()).is_err());
        assert!(rebasing(&work) && status(&work).rebasing);
        assert_eq!(
            plan_rewrite(&work, Rewrite::Drop, &head),
            Err(tr("graph.reason.rebasing").into())
        );
        rebase_abort(&work).unwrap();
        assert!(!rebasing(&work));
        assert_eq!(out(&work, &["rev-parse", "HEAD"]), head);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// 치워 둔 변경을 그래프 이름표로 읽고 적용·꺼내기·브랜치로 꺼내기·버리기를 한다.
    #[test]
    fn stash_entries_round_trip() {
        let (base, work) = scratch("stash");
        commit_file(&work, "a.txt", "1\n", "a");
        let dirty = |text: &str| std::fs::write(work.join("a.txt"), text).unwrap();
        let read = || std::fs::read_to_string(work.join("a.txt")).unwrap();
        let ok = |op: Op| run(&work, &op).unwrap_or_else(|e| panic!("{op:?}: {e}"));
        let stash = || "stash@{0}".to_owned();

        dirty("x\n");
        ok(Op::Stash);
        assert_eq!(read(), "1\n");
        let commits = crate::graph::load(&work).unwrap();
        // stash 커밋은 줄로 나오지 않고 바탕 커밋의 이름표가 된다.
        assert_eq!(commits.len(), 1);
        assert!(
            commits[0]
                .badges
                .iter()
                .any(|b| b.kind == crate::graph::RefKind::Stash && b.name == "stash@{0}")
        );
        assert!(message(&work, "stash@{0}").unwrap().contains("WIP on main"));

        ok(Op::StashApply(stash()));
        assert_eq!(read(), "x\n");
        git(&work, &["checkout", "-q", "--", "a.txt"]);
        ok(Op::StashPop(stash()));
        assert_eq!(read(), "x\n");
        assert_eq!(status(&work).stashes, 0);

        ok(Op::Stash);
        ok(Op::StashBranch {
            name: "from-stash".into(),
            stash: stash(),
        });
        assert_eq!(status(&work).branch.as_deref(), Some("from-stash"));
        assert_eq!(read(), "x\n");

        ok(Op::Stash);
        assert_eq!(status(&work).stashes, 1);
        ok(Op::StashDrop(stash()));
        assert_eq!(status(&work).stashes, 0);
        assert!(Op::StashDrop("--all".into()).args().is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// 로컬 bare 원격만 쓴다. 저장소 설정에 심은 명령이 하나도 돌지 않고 가져오기는 된다.
    // The planted repository commands are Unix shell commands (`touch`).
    #[cfg(unix)]
    #[test]
    fn quiet_fetch_ignores_repo_commands() {
        let base = std::env::temp_dir().join(format!("cozzle-fetch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (bare, src, work) = (base.join("remote.git"), base.join("src"), base.join("work"));
        for d in [&bare, &src, &work] {
            std::fs::create_dir_all(d).unwrap();
        }
        git(&bare, &["init", "-q", "--bare"]);
        git(&src, &["init", "-q"]);
        git(&src, &["commit", "-q", "--allow-empty", "-m", "first"]);
        git(&src, &["push", "-q", bare.to_str().unwrap(), "main"]);
        git(&work, &["init", "-q"]);
        // 원격이 없으면 아무것도 하지 않는다.
        assert_eq!(quiet_fetch_over(&work, &["file"]), Ok(()));
        git(&work, &["remote", "add", "origin", bare.to_str().unwrap()]);
        // 저절로 도는 가져오기는 로컬 경로 원격을 따라가지 않는다.
        assert!(quiet_fetch(&work).is_err());
        let pwned = |n: &str| base.join(n);
        let config = format!(
            "[core]\n\tsshCommand = touch {a}\n\tfsmonitor = touch {b}\n\
             [credential]\n\thelper = !touch {c}\n\
             [remote \"origin\"]\n\tuploadpack = touch {d}; git-upload-pack\n",
            a = pwned("a").display(),
            b = pwned("b").display(),
            c = pwned("c").display(),
            d = pwned("d").display(),
        );
        let path = work.join(".git/config");
        let mut text = std::fs::read_to_string(&path).unwrap();
        text.push_str(&config);
        std::fs::write(&path, text).unwrap();
        assert_eq!(quiet_fetch_over(&work, &["file"]), Ok(()));
        assert!(work.join(".git/refs/remotes/origin/main").exists());
        // ext:: 전송은 저장소가 허용해도 막힌다.
        git(
            &work,
            &[
                "remote",
                "add",
                "evil",
                &format!("ext::sh -c touch% {}", pwned("e").display()),
            ],
        );
        let mut text = std::fs::read_to_string(&path).unwrap();
        text.push_str("[protocol \"ext\"]\n\tallow = always\n");
        std::fs::write(&path, text).unwrap();
        assert!(quiet_fetch_over(&work, &["file"]).is_err());
        for n in ["a", "b", "c", "d", "e"] {
            assert!(!pwned(n).exists(), "{n}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn pull_modes_have_their_own_labels() {
        let labels: std::collections::HashSet<&str> = PullMode::ALL.into_iter().map(PullMode::label).collect();
        assert_eq!(labels.len(), PullMode::ALL.len());
    }

    #[test]
    fn builds_the_remaining_arguments() {
        assert_eq!(args(Op::Fetch), ["fetch", "--all", "--prune", "--no-recurse-submodules"]);
        assert_eq!(args(Op::Pull(PullMode::Rebase)), ["pull", "--rebase"]);
        assert_eq!(args(Op::Push), ["push"]);
        assert_eq!(args(Op::Track("origin/x".into())), ["switch", "--track", "origin/x"]);
        assert_eq!(
            args(Op::CherryPick { hash: "abc".into(), merge: true }),
            ["cherry-pick", "-m", "1", "abc"]
        );
        assert_eq!(
            args(Op::Reset { mode: ResetMode::Soft, hash: "abc".into() }),
            ["reset", "--soft", "abc", "--"]
        );
        assert_eq!(
            args(Op::Reset { mode: ResetMode::Mixed, hash: "abc".into() }),
            ["reset", "--mixed", "abc", "--"]
        );
        assert_eq!(args(Op::Rebase("main".into())), ["rebase", "main"]);
        assert_eq!(args(Op::DeleteTag("v1".into())), ["tag", "-d", "--", "v1"]);
        assert_eq!(
            args(Op::SetUpstream { branch: "b".into(), upstream: "o/b".into() }),
            ["branch", "-u", "o/b", "b"]
        );
        assert_eq!(
            args(Op::Rewrite { kind: Rewrite::Squash, hash: "abc".into(), message: None }),
            ["rebase", "-i", "squash", "abc"]
        );
        assert_eq!(args(Op::RebaseContinue), ["rebase", "--continue"]);
        assert_eq!(args(Op::RebaseAbort), ["rebase", "--abort"]);
    }

    #[test]
    fn a_failure_to_start_git_or_a_sign_in_prompt_reads_as_an_error() {
        let gone = finish(Err(std::io::Error::from(std::io::ErrorKind::NotFound)));
        assert!(gone.is_err_and(|e| !e.is_empty()));
        // A real git that fails with a sign-in message: the hint is added.
        let out = Command::new("git")
            .args(["-c", "alias.auth=!echo 'fatal: Authentication failed for x' >&2; exit 1", "auth"])
            .output();
        let error = finish(out).expect_err("the alias fails");
        assert!(error.ends_with(tr("graph.error.auth")), "{error}");
    }

    #[test]
    fn option_like_names_have_no_message() {
        assert_eq!(message(Path::new("."), "--all"), None);
    }

    /// A rebase stopped on a conflict goes on once the file is resolved and staged.
    #[test]
    fn a_resolved_rebase_continues() {
        let (base, work) = scratch("rebase-continue");
        commit_file(&work, "f.txt", "base\n", "base");
        git(&work, &["switch", "-q", "-c", "side"]);
        commit_file(&work, "f.txt", "side\n", "side");
        git(&work, &["switch", "-q", "main"]);
        commit_file(&work, "f.txt", "main\n", "main");
        git(&work, &["switch", "-q", "side"]);
        assert!(run(&work, &Op::Rebase("main".into())).is_err());
        assert!(rebasing(&work));
        assert!(rebase_continue(&work).is_err(), "the conflict is not resolved yet");
        std::fs::write(work.join("f.txt"), "both\n").unwrap();
        git(&work, &["add", "f.txt"]);
        rebase_continue(&work).unwrap();
        assert!(!rebasing(&work));
        assert_eq!(subjects(&work), ["side", "main", "base"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rewrite_needs_cozzle_cli_and_a_local_repository() {
        let (base, work) = scratch("rewrite-cli");
        commit_file(&work, "a.txt", "1\n", "a");
        commit_file(&work, "b.txt", "2\n", "b");
        let head = out(&work, &["rev-parse", "HEAD"]);
        assert_eq!(
            rewrite_with(&work, Rewrite::Reword, &head, Some("x"), None),
            Err(tr("graph.error.no_cli").into())
        );
        assert_eq!(subjects(&work), ["b", "a"]);
        let _ = std::fs::remove_dir_all(&base);
    }
}
