//! 소스 제어 패널에서 사용자가 누르는 git 동작: 올리기·내리기·되돌리기·커밋·동기화.
//!
//! 사용자가 직접 누른 동작이라 보통 git으로 돌려 훅이 그대로 돈다(읽기만 하는 비교 보기는 `quiet_git`).
//! 비밀번호 창은 띄우지 않는다. 경로는 늘 `--` 뒤에 두고 `GIT_LITERAL_PATHSPECS`로 글자 그대로 읽게 해
//! `*`·`:(top)` 같은 이름이 패턴으로 번지지 않는다.

use std::fs;
use std::path::Path;
use std::process::Stdio;

use crate::git_ops::{self, Op};
use crate::i18n::{tr, tr_args};
use crate::workspace::{self as ws_git, Change};

/// 비교 보기가 그리는 최대 줄 수. 넘치면 자른다.
pub const MAX_DIFF_LINES: usize = 2000;

/// 사용자의 git을 돌린다. 성공하면 표준 출력(비었으면 표준 오류), 실패하면 오류 메시지.
fn user_git(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = ws_git::git_at(root)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| tr_args("ws.git.run_failed", &[("error", &e)]))?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).trim().to_owned();
    let (out, err) = (text(&output.stdout), text(&output.stderr));
    if output.status.success() {
        Ok(if out.is_empty() { err } else { out })
    } else {
        Err(if err.is_empty() { out } else { err })
    }
}

/// `args` 뒤에 `--`와 경로들을 붙여 돌린다.
fn with_paths(root: &Path, args: &[&str], paths: &[String]) -> Result<String, String> {
    let mut all: Vec<&str> = args.to_vec();
    all.push("--");
    all.extend(paths.iter().map(String::as_str));
    user_git(root, &all)
}

fn has_head(root: &Path) -> bool {
    ws_git::quiet_git(root)
        .args(["rev-parse", "--verify", "-q", "HEAD"])
        .output()
        .is_ok_and(|o| o.status.success())
}

/// 바뀐 파일(새 파일·지운 파일·충돌 해결 포함)을 커밋할 목록에 올린다.
pub fn stage(root: &Path, changes: &[Change]) -> Result<String, String> {
    let paths: Vec<String> = changes.iter().flat_map(Change::paths).collect();
    if paths.is_empty() {
        return Ok(String::new());
    }
    with_paths(root, &["add", "--all"], &paths)
}

/// 커밋할 목록에서 내린다. 작업 트리의 내용은 그대로 둔다. 첫 커밋 전에는 목록에서 빼기만 한다.
pub fn unstage(root: &Path, changes: &[Change]) -> Result<String, String> {
    let paths: Vec<String> = changes.iter().flat_map(Change::paths).collect();
    if paths.is_empty() {
        return Ok(String::new());
    }
    if has_head(root) {
        with_paths(root, &["restore", "--staged"], &paths)
    } else {
        with_paths(root, &["rm", "--cached", "-r", "-q"], &paths)
    }
}

/// 올리지 않은 작업 트리 변경을 버린다. 추적하던 파일은 커밋할 목록의 내용으로 되돌리고,
/// 새 파일·새 폴더는 휴지통으로 보낸다(사용자의 다른 파일 삭제와 같다).
pub fn discard(root: &Path, changes: &[Change]) -> Result<String, String> {
    discard_with(root, changes, |path| crate::file_ops::trash(root, path))
}

/// `discard`의 몸통. 새 파일을 없애는 방법을 받는다(테스트는 휴지통 대신 지운다).
fn discard_with(
    root: &Path,
    changes: &[Change],
    remove: impl Fn(&Path) -> Result<(), String>,
) -> Result<String, String> {
    let (new, tracked): (Vec<&Change>, Vec<&Change>) = changes
        .iter()
        .filter(|c| c.in_tree())
        .partition(|c| c.staged == '?');
    let tracked: Vec<String> = tracked.iter().map(|c| c.path.clone()).collect();
    if !tracked.is_empty() {
        crate::git_guard::check_restore(root, &tracked)?;
        with_paths(root, &["restore", "--worktree"], &tracked)?;
    }
    for change in new {
        remove(&root.join(change.path.trim_end_matches('/')))?;
    }
    Ok(String::new())
}

/// 커밋한다. 올린 것이 없으면 모든 변경을 올려 커밋한다(예전 커밋 단추와 같다).
/// `amend`면 마지막 커밋을 고쳐 쓴다. 메시지를 비우면 원래 메시지를 둔다.
pub fn commit(root: &Path, message: &str, amend: bool) -> Result<String, String> {
    let nothing_staged = ws_git::quiet_git(root)
        .args(["diff", "--cached", "--quiet"])
        .status()
        .is_ok_and(|s| s.success());
    if nothing_staged && !amend {
        user_git(root, &["add", "--all"])?;
    }
    commit_staged(root, message, amend)
}

/// Commits what is staged and adds nothing.
pub fn commit_staged(root: &Path, message: &str, amend: bool) -> Result<String, String> {
    if !amend {
        let staged = ws_git::quiet_git(root).args(["diff", "--cached", "--quiet"]).output().map_err(|e| e.to_string())?;
        match staged.status.code() {
            Some(1) => {}
            Some(0) => return Err("nothing is staged".into()),
            _ => return Err(String::from_utf8_lossy(&staged.stderr).trim().to_owned()),
        }
    }
    let mut args = vec!["commit"];
    if amend {
        args.push("--amend");
    }
    if message.is_empty() {
        if !amend {
            return Err(tr("app.git.need_message").into());
        }
        args.push("--no-edit");
    } else {
        args.extend(["--message", message]);
    }
    user_git(root, &args).map(first_line)
}

fn first_line(out: String) -> String {
    out.lines().next().unwrap_or("").to_owned()
}

/// 올리기. 따라가는 원격 브랜치가 없으면 원격에 같은 이름으로 처음 올린다.
pub fn push(root: &Path) -> Result<String, String> {
    let status = git_ops::status(root);
    let op = match (&status.branch, &status.upstream, &status.remote) {
        (Some(branch), None, Some(remote)) => Op::Publish {
            remote: remote.clone(),
            branch: branch.clone(),
        },
        _ => Op::Push,
    };
    git_ops::run(root, &op).map(|out| {
        if out.is_empty() {
            tr("ws.git.pushed").into()
        } else {
            out
        }
    })
}

/// 저장소 설정대로 당겨온다.
pub fn pull(root: &Path) -> Result<String, String> {
    let mode = git_ops::status(root)
        .pull
        .unwrap_or(git_ops::PullMode::Merge);
    git_ops::run(root, &Op::Pull(mode))
}

/// 동기화: 따라가는 원격 브랜치가 있으면 당겨온 뒤 올리고, 없으면 처음 올린다.
pub fn sync(root: &Path) -> Result<String, String> {
    if git_ops::status(root).upstream.is_some() {
        pull(root)?;
    }
    push(root)
}

/// 이 저장소의 브랜치들(이름 순).
pub fn branches(root: &Path) -> Vec<String> {
    let Ok(output) = ws_git::quiet_git(root)
        .args(["for-each-ref", "--format=%(refname:short)", "refs/heads"])
        .output()
    else {
        return Vec::new();
    };
    let mut names: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect();
    names.sort();
    names
}

/// 새 브랜치를 만들어 옮겨 간다. 이름은 git 참조 규칙으로 먼저 본다.
pub fn new_branch(root: &Path, name: &str) -> Result<String, String> {
    let name = name.trim();
    git_ops::check_name(root, name, git_ops::NameKind::Branch)?;
    git_ops::run(root, &Op::NewBranch(name.to_owned()))
}

/// 폴더를 새 Git 저장소로 만든다.
pub fn init(dir: &Path) -> Result<String, String> {
    user_git(dir, &["init"]).map(first_line)
}

/// 저장소 맨 위 `.gitignore`에 경로 하나를 더한다. 그 경로만 맞도록 `/`로 시작하고 패턴 글자는 막는다.
pub fn ignore(root: &Path, rel: &str) -> Result<String, String> {
    // 줄바꿈이 든 이름은 규칙 여러 줄이 되어 버린다.
    if rel.contains(['\n', '\r']) {
        return Err(tr("app.git.invalid_path").into());
    }
    let file = root.join(".gitignore");
    // 저장소가 `.gitignore`를 링크로 두어 저장소 밖 파일에 쓰게 하지 못하게 한다.
    if fs::symlink_metadata(&file).is_ok_and(|m| !m.is_file()) {
        return Err(tr("app.git.gitignore_not_file").into());
    }
    let mut text = match fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        // Else one that cannot be read would be replaced by this one line.
        Err(e) => return Err(format!(".gitignore: {e}")),
    };
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&ignore_line(rel));
    text.push('\n');
    fs::write(&file, text).map_err(|e| e.to_string())?;
    Ok(String::new())
}

fn ignore_line(rel: &str) -> String {
    let mut line = String::from("/");
    for c in rel.chars() {
        if matches!(c, '\\' | '*' | '?' | '[' | '!' | '#') {
            line.push('\\');
        }
        line.push(c);
    }
    // 끝 공백은 git이 버리므로 막는다.
    if line.ends_with(' ') {
        line.pop();
        line.push_str("\\ ");
    }
    line
}

/// 파일 하나의 변경 내용(통합 diff). `staged`면 커밋할 목록과 마지막 커밋의 차이,
/// 아니면 작업 트리와 커밋할 목록의 차이. 새 파일은 내용 전체를 더한 줄로 보인다.
pub fn diff(root: &Path, change: &Change, staged: bool) -> Result<String, String> {
    if !staged && change.staged == '?' {
        let path = root.join(&change.path);
        // A new folder ends in `/`; on a server `is_dir` cannot see it.
        if change.path.ends_with('/') || path.is_dir() {
            return Ok(String::new());
        }
        let text = ws_git::read_text(&path)?;
        return Ok(text.lines().map(|l| format!("+{l}\n")).collect());
    }
    let mut command = ws_git::quiet_git(root);
    command.env("GIT_LITERAL_PATHSPECS", "1").args([
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--ignore-submodules=dirty",
    ]);
    if staged {
        command.arg("--cached");
    }
    command.arg("--").args(change.paths());
    let output = command
        .output()
        .map_err(|e| tr_args("ws.git.run_failed", &[("error", &e)]))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    // 머리 줄(diff --git, index, ---, +++)은 빼고 덩어리부터 보인다.
    let text = String::from_utf8_lossy(&output.stdout);
    let body = match text.find("\n@@") {
        Some(at) => &text[at + 1..],
        None => text.lines().last().unwrap_or(""),
    };
    Ok(body.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::read_repo;
    use std::path::PathBuf;

    fn repo(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cozzle-scm-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dir = dunce::canonicalize(&dir).unwrap();
        for args in [
            vec!["init", "-q", "-b", "main"],
            vec!["config", "user.email", "test@example.com"],
            vec!["config", "user.name", "Test"],
        ] {
            user_git(&dir, &args).unwrap();
        }
        dir
    }

    fn changes(dir: &Path) -> Vec<Change> {
        read_repo(dir, dir.to_path_buf()).changes
    }

    fn find(dir: &Path, path: &str) -> Change {
        changes(dir).into_iter().find(|c| c.path == path).unwrap()
    }

    // Uses a file name with `*`, which Windows does not allow.
    #[cfg(unix)]
    #[test]
    fn stages_and_unstages_before_and_after_first_commit() {
        let dir = repo("stage");
        fs::write(dir.join("a.txt"), "a\n").unwrap();
        fs::write(dir.join("*.txt"), "star\n").unwrap();
        // 첫 커밋 전에도 올리고 내릴 수 있다. `*`는 패턴이 아니라 이름 그대로다.
        stage(&dir, &[find(&dir, "*.txt")]).unwrap();
        assert!(find(&dir, "*.txt").in_index());
        assert!(!find(&dir, "a.txt").in_index());
        unstage(&dir, &[find(&dir, "*.txt")]).unwrap();
        assert!(changes(&dir).iter().all(|c| c.staged == '?'));

        // 올린 게 없으면 모두 올려 커밋한다.
        commit(&dir, "첫 커밋", false).unwrap();
        assert!(changes(&dir).is_empty());

        // 지운 파일·고친 파일을 올렸다 내린다.
        fs::remove_file(dir.join("a.txt")).unwrap();
        fs::write(dir.join("*.txt"), "changed\n").unwrap();
        let all = changes(&dir);
        stage(&dir, &all).unwrap();
        assert!(changes(&dir).iter().all(|c| c.in_index() && !c.in_tree()));
        assert_eq!(find(&dir, "a.txt").staged, 'D');
        unstage(&dir, &changes(&dir)).unwrap();
        assert!(changes(&dir).iter().all(|c| !c.in_index() && c.in_tree()));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn renames_move_both_paths() {
        let dir = repo("rename");
        fs::write(dir.join("old.txt"), "same\n").unwrap();
        commit(&dir, "i", false).unwrap();
        user_git(&dir, &["mv", "old.txt", "new name.txt"]).unwrap();
        let renamed = find(&dir, "new name.txt");
        assert_eq!(renamed.staged, 'R');
        assert_eq!(renamed.orig.as_deref(), Some("old.txt"));
        assert!(diff(&dir, &renamed, true).is_ok());
        // 내리면 지운 파일과 새 파일 둘로 돌아간다.
        unstage(&dir, &[renamed]).unwrap();
        assert_eq!(find(&dir, "old.txt").unstaged, 'D');
        assert_eq!(find(&dir, "new name.txt").staged, '?');
        // 다시 둘을 올리면 이름 바꿈으로 합쳐진다.
        stage(&dir, &changes(&dir)).unwrap();
        assert_eq!(find(&dir, "new name.txt").staged, 'R');
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn discards_tree_changes_and_new_files() {
        let dir = repo("discard");
        fs::write(dir.join("a.txt"), "a\n").unwrap();
        fs::write(dir.join("b.txt"), "b\n").unwrap();
        commit(&dir, "i", false).unwrap();
        fs::write(dir.join("a.txt"), "staged\n").unwrap();
        stage(&dir, &[find(&dir, "a.txt")]).unwrap();
        fs::write(dir.join("a.txt"), "staged and more\n").unwrap();
        fs::remove_file(dir.join("b.txt")).unwrap();
        fs::create_dir_all(dir.join("new")).unwrap();
        fs::write(dir.join("new/c.txt"), "c\n").unwrap();
        let tree = find(&dir, "a.txt");
        assert!(tree.in_index() && tree.in_tree());
        assert!(
            diff(&dir, &tree, false)
                .unwrap()
                .contains("+staged and more")
        );
        assert_eq!(diff(&dir, &find(&dir, "new/"), false).unwrap(), "");

        discard_with(&dir, &changes(&dir), |p| {
            fs::remove_dir_all(p)
                .or_else(|_| fs::remove_file(p))
                .map_err(|e| e.to_string())
        })
        .unwrap();
        // 올린 것은 남고 작업 트리만 그 내용으로 돌아간다.
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "staged\n");
        assert!(dir.join("b.txt").exists());
        assert!(!dir.join("new").exists());
        let left = changes(&dir);
        assert_eq!(left.len(), 1);
        assert!(left[0].in_index() && !left[0].in_tree());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn commits_staged_only_and_amends() {
        let dir = repo("commit");
        fs::write(dir.join("a.txt"), "a\n").unwrap();
        commit(&dir, "first", false).unwrap();
        fs::write(dir.join("a.txt"), "a2\n").unwrap();
        fs::write(dir.join("b.txt"), "b\n").unwrap();
        stage(&dir, &[find(&dir, "a.txt")]).unwrap();
        commit(&dir, "second", false).unwrap();
        // 올린 것만 커밋했다.
        assert_eq!(find(&dir, "b.txt").staged, '?');
        assert!(commit(&dir, "", false).is_err());
        // 메시지 없이 고쳐 쓰면 원래 메시지가 남는다.
        stage(&dir, &[find(&dir, "b.txt")]).unwrap();
        commit(&dir, "", true).unwrap();
        commit(&dir, "second, amended", true).unwrap();
        let log = user_git(&dir, &["log", "--format=%s"]).unwrap();
        assert_eq!(log, "second, amended\nfirst");
        assert!(changes(&dir).is_empty());
        assert_eq!(branches(&dir), vec!["main"]);
        new_branch(&dir, "feat/x").unwrap();
        assert!(new_branch(&dir, "-x").is_err());
        assert_eq!(branches(&dir), vec!["feat/x", "main"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    // Uses a file name with `*`, which Windows does not allow.
    #[cfg(unix)]
    #[test]
    fn ignores_one_path_literally() {
        assert_eq!(ignore_line("a/b.log"), "/a/b.log");
        assert_eq!(ignore_line("#x*[1]"), "/\\#x\\*\\[1]");
        assert_eq!(ignore_line("t "), "/t\\ ");
        let dir = repo("ignore");
        fs::write(dir.join(".gitignore"), "target").unwrap();
        fs::write(dir.join("*.log"), "").unwrap();
        fs::write(dir.join("x.log"), "").unwrap();
        ignore(&dir, "*.log").unwrap();
        assert_eq!(
            fs::read_to_string(dir.join(".gitignore")).unwrap(),
            "target\n/\\*.log\n"
        );
        let paths: Vec<String> = changes(&dir).into_iter().map(|c| c.path).collect();
        assert!(paths.contains(&"x.log".to_owned()));
        assert!(!paths.contains(&"*.log".to_owned()));
        assert!(ignore(&dir, "a\nb").is_err());
        #[cfg(unix)]
        {
            let outside = dir.with_extension("outside");
            fs::write(&outside, "keep").unwrap();
            fs::remove_file(dir.join(".gitignore")).unwrap();
            std::os::unix::fs::symlink(&outside, dir.join(".gitignore")).unwrap();
            assert!(ignore(&dir, "x.log").is_err());
            assert_eq!(fs::read_to_string(&outside).unwrap(), "keep");
            fs::remove_file(&outside).unwrap();
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn inits_a_repository() {
        let dir = std::env::temp_dir().join(format!("cozzle-scm-init-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        init(&dir).unwrap();
        assert!(dir.join(".git").is_dir());
        fs::remove_dir_all(&dir).unwrap();
    }
}
