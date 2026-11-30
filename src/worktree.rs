//! 에이전트마다 따로 쓰는 git worktree. 여러 에이전트가 한 저장소에서 같은 파일을 고치다 부딪히지 않게
//! 저장소 옆 `<이름>.worktrees/<브랜치>`에 새 브랜치로 체크아웃해 준다.
//!
//! 만들기·병합·지우기는 사용자(또는 사용자의 에이전트)가 고른 동작이라 그래프 동작처럼 보통 git으로 돌리고,
//! 읽기만 하는 질문은 `quiet_git`으로 한다. 강제 옵션(`--force`, `-D`, `reset --hard`)은 쓰지 않는다.
//! 커밋하지 않은 변경이 있는 worktree는 지우지 않고 휴지통으로 보낸다.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::git_ops::{self, NameKind, Op};
use crate::i18n::{tr, tr_args};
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
    Some(origin.canonicalize().unwrap_or_else(|_| origin.to_path_buf()))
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

/// 읽기만 하는 git 질문. 실패하면 None.
fn ask(dir: &Path, args: &[&str]) -> Option<String> {
    let o = ws_git::quiet_git(dir).args(args).output().ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// 사용자의 git. 그래프 동작과 같은 방식이다.
fn user_git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .stdin(Stdio::null())
        .output();
    git_ops::finish(output)
}

/// 커밋하지 않은 변경(새 파일 포함) 수.
pub fn changes(dir: &Path) -> usize {
    ask(dir, &["--no-optional-locks", "status", "--porcelain"])
        .map_or(0, |out| out.lines().count())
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

/// 새 브랜치로 worktree를 만든다. 이름이 없으면 자동 이름. 만든 (폴더, 브랜치).
pub fn add(origin: &Path, branch: Option<&str>) -> Result<(PathBuf, String), String> {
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
    user_git(origin, &["worktree", "add", "-b", &branch, &path])?;
    Ok((dir, branch))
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

/// worktree를 떼어 낸다. 변경이 없으면 `git worktree remove`(강제 없이), 있으면 `discard`일 때만
/// 폴더를 휴지통으로 보내고 기록을 정리한다. 브랜치는 남긴다.
pub fn remove(worktree: &Path, discard: bool) -> Result<(), String> {
    let origin = origin_of(worktree).ok_or_else(|| tr("worktree.error.not_worktree"))?;
    if changes(worktree) == 0 {
        let path = worktree.to_string_lossy().into_owned();
        return user_git(&origin, &["worktree", "remove", &path]).map(|_| ());
    }
    if !discard {
        return Err(tr("worktree.error.dirty").into());
    }
    let parent = worktree.parent().ok_or_else(|| tr("worktree.error.not_worktree"))?;
    crate::file_ops::trash(parent, worktree)?;
    user_git(&origin, &["worktree", "prune"]).map(|_| ())
}

/// 병합 결과.
#[derive(Debug, PartialEq)]
pub enum Merged {
    /// 병합하고 worktree를 떼어 냈다. 브랜치를 지웠으면 true.
    Done { branch: String, deleted: bool },
    /// 충돌로 멈췄다. 원래 저장소에서 풀어야 한다.
    Conflict { origin: PathBuf },
}

/// worktree의 브랜치를 원래 저장소의 지금 브랜치로 병합하고, 되면 worktree를 떼고 브랜치를
/// `branch -d`(병합된 것만)로 지운다. 커밋하지 않은 변경이 있으면 시작하지 않는다.
pub fn merge(worktree: &Path) -> Result<Merged, String> {
    let origin = origin_of(worktree).ok_or_else(|| tr("worktree.error.not_worktree"))?;
    let branch = match ws_git::head_branch(worktree) {
        Some((name, false)) => name,
        _ => return Err(tr("worktree.error.detached").into()),
    };
    if changes(worktree) > 0 {
        return Err(tr("worktree.error.dirty").into());
    }
    let (result, _) = crate::conflicts::run(&origin, &Op::Merge(branch.clone()));
    if let Err(error) = result {
        return if crate::conflicts::load(&origin).active() {
            Ok(Merged::Conflict { origin })
        } else {
            Err(error)
        };
    }
    remove(worktree, false)?;
    let deleted = git_ops::run(
        &origin,
        &Op::DeleteBranch {
            name: branch.clone(),
            force: false,
        },
    )
    .is_ok();
    Ok(Merged::Done { branch, deleted })
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// 임시 폴더의 저장소에서만 돈다.
    #[test]
    fn adds_merges_and_removes() {
        let base = std::env::temp_dir().join(format!("cozzle-wt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let origin = base.join("app");
        fs::create_dir_all(&origin).unwrap();
        let origin = origin.canonicalize().unwrap();
        git(&origin, &["init", "-q", "-b", "main"]);
        fs::write(origin.join("a.txt"), "a\n").unwrap();
        git(&origin, &["add", "."]);
        git(&origin, &["commit", "-q", "-m", "first"]);

        let (dir, branch) = add(&origin, None).unwrap();
        assert_eq!(branch, "agent-1");
        assert_eq!(origin_of(&dir), Some(origin.clone()));
        assert_eq!(origin_for(&dir), Some(origin.clone()));
        assert_eq!(list(&origin).len(), 1);
        // 같은 이름은 다시 만들지 않는다. 자동 이름은 다음 번호.
        assert!(add(&origin, Some("agent-1")).is_err());
        let (other, second) = add(&origin, None).unwrap();
        assert_eq!(second, "agent-2");

        // 커밋하지 않은 변경이 있으면 병합도 지우기도 하지 않는다.
        fs::write(dir.join("b.txt"), "b\n").unwrap();
        assert!(merge(&dir).is_err());
        assert!(remove(&dir, false).is_err());
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "b"]);
        assert_eq!(
            merge(&dir).unwrap(),
            Merged::Done {
                branch: "agent-1".into(),
                deleted: true
            }
        );
        assert!(origin.join("b.txt").is_file());
        assert!(!dir.exists());

        // 닫기만: 브랜치는 남는다.
        remove(&other, false).unwrap();
        assert!(!other.exists());
        assert!(ask(&origin, &["rev-parse", "--verify", "-q", "refs/heads/agent-2"]).is_some());
        assert!(list(&origin).is_empty());

        // 충돌하면 원래 저장소에 멈춘 병합이 남는다.
        let (third, _) = add(&origin, Some("feat/x")).unwrap();
        fs::write(third.join("a.txt"), "x\n").unwrap();
        git(&third, &["commit", "-qam", "x"]);
        fs::write(origin.join("a.txt"), "y\n").unwrap();
        git(&origin, &["commit", "-qam", "y"]);
        assert_eq!(
            merge(&third).unwrap(),
            Merged::Conflict {
                origin: origin.clone()
            }
        );
        assert!(third.exists());
        fs::remove_dir_all(&base).unwrap();
    }
}
