//! Stops a Git action that would replace files Git does not track. Git itself refuses that only for files
//! it does not ignore, so an ignored one, such as a local `.env`, would be gone without a word.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Stdio;

use crate::git_ops::{Op, PullMode, ResetMode, finish};
use crate::i18n::tr_args;
use crate::workspace as ws_git;

/// Fails when `op` would write over a file that Git does not track, unless the file already holds the same.
/// A pull fetches first, because only then it is known what it brings.
pub fn check(root: &Path, op: &Op) -> Result<(), String> {
    // Files on a server are not read from here.
    if crate::remote::locate(root).is_some() {
        return Ok(());
    }
    let incoming = incoming(root, op)?;
    if incoming.is_empty() {
        return Ok(());
    }
    let index = Index::read(root)?;
    let mut lost = Vec::new();
    for file in &incoming {
        if let Some(at) = replaced(root, file, &index)?
            && !lost.contains(&at)
        {
            lost.push(at);
        }
    }
    if lost.is_empty() {
        return Ok(());
    }
    const SHOWN: usize = 5;
    let more = lost.len().saturating_sub(SHOWN);
    let mut names = lost.iter().take(SHOWN).cloned().collect::<Vec<_>>().join(", ");
    if more > 0 {
        names.push_str(&format!(" +{more}"));
    }
    Err(tr_args("graph.error.would_replace", &[("files", &names)]))
}

/// A file the action writes: its path from the top of the repository, and the blob.
#[derive(Debug, PartialEq)]
struct Incoming {
    path: String,
    blob: String,
}

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = ws_git::quiet_git(root)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() { Ok(out.stdout) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_owned()) }
}

fn rev(root: &Path, name: &str) -> Option<String> {
    let out = git(root, &["rev-parse", "--verify", "--quiet", "--end-of-options", &format!("{name}^{{commit}}")]).ok()?;
    Some(String::from_utf8_lossy(&out).trim().to_owned()).filter(|hash| !hash.is_empty())
}

/// What `op` may write into the work tree. Empty for a commit Git does not know: it then says so itself.
fn incoming(root: &Path, op: &Op) -> Result<Vec<Incoming>, String> {
    let find = |name: &str| rev(root, name);
    // Before the first commit everything is new.
    let head = match find("HEAD") {
        Some(head) => head,
        None => String::from_utf8_lossy(&git(root, &["hash-object", "-t", "tree", "--stdin"])?).trim().to_owned(),
    };
    let switch = |to: Option<String>| to.map_or_else(|| Ok(Vec::new()), |to| changes(root, &head, &to));
    let merge = |with: Option<String>| -> Result<Vec<Incoming>, String> {
        let Some(with) = with else { return Ok(Vec::new()) };
        // Only what the other side changed. Without a common commit that is all of it.
        let base = git(root, &["merge-base", &head, &with]).ok();
        let base = base.map(|b| String::from_utf8_lossy(&b).trim().to_owned()).unwrap_or_else(|| head.clone());
        changes(root, &base, &with)
    };
    // Goes to the new base, then writes each commit again.
    let replay = |onto: Option<String>| -> Result<Vec<Incoming>, String> {
        let Some(onto) = onto else { return Ok(Vec::new()) };
        let mut files = changes(root, &head, &onto)?;
        let range = format!("{onto}..{head}");
        let log = ["log", "--format=", "--raw", "--no-abbrev", "--no-renames", "--no-relative", "--diff-filter=d", "-z", &range, "--"];
        files.extend(parse(&git(root, &log)?));
        Ok(files)
    };
    // One commit, put on top of the work tree or taken back.
    let single = |hash: &str, back: bool| -> Result<Vec<Incoming>, String> {
        match (find(hash), find(&format!("{hash}^1"))) {
            (Some(commit), Some(parent)) if back => changes(root, &commit, &parent),
            (Some(commit), Some(parent)) => changes(root, &parent, &commit),
            // The first commit of a repository.
            (Some(commit), None) if !back => {
                let args = ["diff-tree", "--root", "--no-commit-id", "-r", "--raw", "--no-abbrev", "-z", &commit];
                Ok(parse(&git(root, &args)?))
            }
            _ => Ok(Vec::new()),
        }
    };
    match op {
        Op::Checkout(name) => switch(find(&format!("refs/heads/{name}")).or_else(|| on_a_remote(root, name))),
        Op::CheckoutDetached(hash) | Op::Reset { mode: ResetMode::Hard, hash } => switch(find(hash)),
        Op::Track(name) => switch(find(&format!("refs/remotes/{name}"))),
        Op::Merge(name) => merge(find(name)),
        Op::Rebase(name) => replay(find(name)),
        Op::Rewrite { hash, .. } => replay(find(&format!("{hash}^1"))),
        Op::Pull(mode) => {
            let fetch = ws_git::git_at(root).arg("fetch").env("GIT_TERMINAL_PROMPT", "0").stdin(Stdio::null()).output();
            finish(fetch)?;
            let upstream = find("@{upstream}");
            if *mode == PullMode::Rebase { replay(upstream) } else { merge(upstream) }
        }
        Op::CherryPick { hash, .. } => single(hash, false),
        Op::Revert { hash, .. } => single(hash, true),
        Op::Pop => single("stash@{0}", false),
        Op::StashApply(stash) | Op::StashPop(stash) => single(stash, false),
        Op::StashBranch { stash, .. } => {
            let mut files = switch(find(&format!("{stash}^1")))?;
            files.extend(single(stash, false)?);
            Ok(files)
        }
        _ => Ok(Vec::new()),
    }
}

/// `git switch <name>` makes the branch from a remote one of that name.
fn on_a_remote(root: &Path, name: &str) -> Option<String> {
    let refs = git(root, &["for-each-ref", "--format=%(refname)", "refs/remotes"]).ok()?;
    let refs = String::from_utf8_lossy(&refs).into_owned();
    let is_named = |r: &&str| r.strip_prefix("refs/remotes/").and_then(|r| r.split_once('/')).is_some_and(|(_, n)| n == name);
    rev(root, refs.lines().find(is_named)?)
}

fn changes(root: &Path, from: &str, to: &str) -> Result<Vec<Incoming>, String> {
    let args = ["diff", "--raw", "--no-abbrev", "--no-renames", "--no-relative", "--diff-filter=d", "-z", from, to, "--"];
    Ok(parse(&git(root, &args)?))
}

/// Reads `:<old mode> <new mode> <old blob> <new blob> <status>`, NUL, `<path>`, NUL.
fn parse(raw: &[u8]) -> Vec<Incoming> {
    let text = String::from_utf8_lossy(raw);
    let mut parts = text.split('\0').map(|p| p.trim_start_matches('\n')).filter(|p| !p.is_empty());
    let mut files = Vec::new();
    while let Some(meta) = parts.next() {
        let Some(path) = parts.next() else { break };
        let fields: Vec<&str> = meta.trim_start_matches(':').split(' ').collect();
        // A submodule stays a folder of its own.
        if let [_, mode, _, blob, _] = fields[..]
            && mode != "160000"
            && mode != "000000"
        {
            files.push(Incoming { path: path.to_owned(), blob: blob.to_owned() });
        }
    }
    files
}

struct Index {
    paths: HashSet<String>,
    /// The file system does not tell `A` from `a`, so a tracked file can lie there in another spelling.
    ignores_case: bool,
}

impl Index {
    fn read(root: &Path) -> Result<Self, String> {
        let is_set = git(root, &["config", "--type=bool", "--get", "core.ignorecase"]);
        let ignores_case = is_set.is_ok_and(|v| v.starts_with(b"true"));
        let list = git(root, &["ls-files", "-z"])?;
        let paths = String::from_utf8_lossy(&list).split('\0').map(|p| Self::key(p, ignores_case)).collect();
        Ok(Self { paths, ignores_case })
    }

    fn key(path: &str, ignores_case: bool) -> String {
        if ignores_case { path.to_lowercase() } else { path.to_owned() }
    }

    fn has(&self, path: &str) -> bool {
        self.paths.contains(&Self::key(path, self.ignores_case))
    }
}

/// The path of what `file` would replace: something at its place, or a file where it needs a folder.
fn replaced(root: &Path, file: &Incoming, index: &Index) -> Result<Option<String>, String> {
    if index.has(&file.path) {
        return Ok(None);
    }
    let mut at = root.to_path_buf();
    let mut rel = String::new();
    let parts: Vec<&str> = file.path.split('/').collect();
    for (i, part) in parts.iter().enumerate() {
        at.push(part);
        if i > 0 {
            rel.push('/');
        }
        rel.push_str(part);
        let meta = match std::fs::symlink_metadata(&at) {
            Ok(meta) => meta,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            // Not knowing is no reason to write there.
            Err(e) => return Err(format!("{}: {e}", at.display())),
        };
        let is_last = i + 1 == parts.len();
        if meta.is_dir() {
            if !is_last {
                continue;
            }
            let inside = git(root, &["ls-files", "--others", "-z", "--", &format!(":(top,literal){rel}/")])?;
            return Ok((!inside.is_empty()).then_some(rel));
        }
        // Git replaces its own files.
        if index.has(&rel) {
            return Ok(None);
        }
        let is_same = is_last
            && meta.is_file()
            && git(root, &["hash-object", "--", &at.to_string_lossy()])
                .is_ok_and(|hash| String::from_utf8_lossy(&hash).trim() == file.blob);
        return Ok((!is_same).then_some(rel));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_ui::Repo;
    use crate::conflicts;

    /// `main` without `.env` and `a`, which are ignored there; `other` and its commits hold them.
    fn repo(name: &str) -> Repo {
        let repo = Repo::new(name);
        let git = |args: &[&str]| repo.git_ok(args).unwrap_or_else(|| panic!("{args:?}"));
        repo.commit("base.txt", "base\n", "base");
        git(&["switch", "-q", "-c", "other"]);
        repo.commit(".env", "theirs\n", "env");
        std::fs::create_dir(repo.work.join("a")).expect("makes a folder");
        repo.commit("a/b", "b\n", "folder");
        git(&["push", "-q", "origin", "other"]);
        git(&["switch", "-q", "main"]);
        repo.commit("main.txt", "main\n", "main");
        std::fs::write(repo.work.join(".git/info/exclude"), ".env\na\n").expect("writes");
        repo
    }

    fn write(repo: &Repo, file: &str, text: &str) {
        std::fs::write(repo.work.join(file), text).expect("writes");
    }

    #[test]
    fn an_ignored_file_is_never_replaced() {
        let repo = repo("guard-ops");
        let rev = |name: &str| super::rev(&repo.work, name).expect(name);
        let (env, tip) = (rev("other^"), rev("other"));
        repo.git_ok(&["branch", "-q", "--set-upstream-to=origin/other"]).expect("follows");
        let ops = || {
            [
                Op::Checkout("other".into()),
                Op::CheckoutDetached(tip.clone()),
                Op::Reset { mode: ResetMode::Hard, hash: tip.clone() },
                Op::Merge("other".into()),
                Op::Rebase("other".into()),
                Op::CherryPick { hash: env.clone(), merge: false },
                Op::Pull(PullMode::Merge),
                Op::Pull(PullMode::Rebase),
                Op::Pull(PullMode::FfOnly),
            ]
        };
        let head = rev("HEAD");
        write(&repo, ".env", "mine\n");
        for op in ops() {
            for result in [crate::git_ops::run(&repo.work, &op), conflicts::run(&repo.work, &op).0] {
                assert!(result.expect_err("refused").contains(".env"), "{op:?}");
            }
            assert_eq!(std::fs::read_to_string(repo.work.join(".env")).expect("reads"), "mine\n", "{op:?}");
            assert_eq!(rev("HEAD"), head, "{op:?}");
        }
        // The same contents: nothing is lost. A file where the other side has a folder is.
        write(&repo, ".env", "theirs\n");
        assert_eq!(check(&repo.work, &Op::CherryPick { hash: env.clone(), merge: false }), Ok(()));
        write(&repo, "a", "a file\n");
        assert!(check(&repo.work, &Op::Checkout("other".into())).expect_err("refused").contains(": a."));
        std::fs::remove_file(repo.work.join("a")).expect("removes");
        for op in ops() {
            assert_eq!(check(&repo.work, &op), Ok(()), "{op:?}");
        }
        crate::git_ops::run(&repo.work, &Op::Checkout("other".into())).expect("switches");
        // Back on main `.env` goes away; taking its removal back would write it again.
        repo.git_ok(&["rm", "-q", "--cached", ".env"]).expect("stops tracking");
        repo.git_ok(&["commit", "-qm", "untrack"]).expect("commits");
        write(&repo, ".env", "mine\n");
        assert!(check(&repo.work, &Op::Revert { hash: "HEAD".into(), merge: false }).is_err());
        assert!(check(&repo.work, &Op::Rewrite { kind: crate::git_ops::Rewrite::Drop, hash: "HEAD".into(), message: None }).is_err());
        // Merging a branch that never touched it since does not write it.
        repo.git_ok(&["branch", "old", "HEAD^"]).expect("branches");
        assert_eq!(check(&repo.work, &Op::Merge("old".into())), Ok(()));
    }

    #[test]
    fn a_stash_does_not_replace_one_either() {
        let repo = Repo::new("guard-stash");
        repo.commit(".env", "one\n", "env");
        write(&repo, ".env", "two\n");
        repo.git_ok(&["stash", "-q"]).expect("stashes");
        repo.git_ok(&["rm", "-q", "--cached", ".env"]).expect("stops tracking");
        repo.git_ok(&["commit", "-qm", "untrack"]).expect("commits");
        write(&repo, ".env", "mine\n");
        for op in [Op::Pop, Op::StashApply("stash@{0}".into()), Op::StashPop("stash@{0}".into())] {
            assert!(check(&repo.work, &op).is_err(), "{op:?}");
        }
        assert_eq!(check(&repo.work, &Op::StashApply("stash@{7}".into())), Ok(()), "git reports that one");
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_cannot_be_read_refuses() {
        use std::os::unix::fs::PermissionsExt as _;
        let repo = repo("guard-denied");
        let dir = repo.work.join("a");
        std::fs::create_dir(&dir).expect("makes a folder");
        write(&repo, "a/b", "mine\n");
        let mode = |bits| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(bits)).expect("sets");
        mode(0o000);
        // Root reads everything.
        let is_denied = std::fs::symlink_metadata(dir.join("b")).is_err();
        let result = check(&repo.work, &Op::Checkout("other".into()));
        mode(0o755);
        assert!(result.is_err() || !is_denied);
    }
}
