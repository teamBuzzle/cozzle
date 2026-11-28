//! 그래프 탭에서 사용자가 누르는 git 동작.
//!
//! 사용자가 직접 고른 동작이라 보통 git으로 돌린다. 사용자의 훅·자격 증명 도우미가 그대로 돈다
//! (읽기만 하는 상태 조회는 `quiet_git`). 비밀번호 창은 띄우지 않는다: `GIT_TERMINAL_PROMPT=0`이고,
//! 인증이 필요해 실패하면 터미널 탭에서 하라고 알린다.
//! 이름표·입력한 이름 같은 값이 `-`로 시작하면 git이 옵션으로 읽으므로 막는다.

use std::path::Path;
use std::process::{Command, Stdio};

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
}

impl Op {
    pub fn args(&self) -> Result<Vec<String>, String> {
        let tag_ref;
        match self {
            Op::Fetch => build(&[Opt("fetch"), Opt("--all"), Opt("--prune")]),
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
        }
    }
}

/// 올릴 이름을 `refs/<kind>/<name>:refs/<kind>/<name>`로 못 박는다. `+`(강제)나 `:`(다른 곳에 쓰기·지우기)가
/// 든 이름이 refspec으로 읽히지 않게 막는다.
fn refspec(kind: &str, name: &str) -> Result<String, String> {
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
pub fn run(root: &Path, op: &Op) -> Result<String, String> {
    let args = op.args()?;
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(&args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| tr_args("graph.error.git_failed", &[("error", &e)]))?;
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
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub stashes: usize,
    /// 커밋하지 않은 추적 파일 변경이 있다.
    pub dirty: bool,
    pub pull: Option<PullMode>,
    /// 새 브랜치를 올릴 원격(origin, 없으면 첫 원격).
    pub remote: Option<String>,
    /// origin이 github.com이면 `소유자/이름`.
    pub github: Option<String>,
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
    let github = remotes
        .iter()
        .any(|r| r == "origin")
        .then(|| read(&["remote", "get-url", "origin"]))
        .flatten()
        .and_then(|u| crate::avatar::github_repo(&u));
    Status {
        upstream,
        ahead,
        behind,
        stashes: read(&["stash", "list"]).map_or(0, |t| t.lines().count()),
        dirty: read(&["status", "--porcelain", "--untracked-files=no"])
            .is_some_and(|t| !t.is_empty()),
        pull: Some(pull_mode(
            &read(&["config", "--get", "pull.rebase"]).unwrap_or_default(),
            &read(&["config", "--get", "pull.ff"]).unwrap_or_default(),
        )),
        remote,
        github,
        branch,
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

    fn args(op: Op) -> Vec<String> {
        op.args().unwrap()
    }

    #[test]
    fn builds_arguments() {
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
}
