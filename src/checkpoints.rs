//! Checkpoints of the working tree at the start of each agent turn, apart from the user's Git history.
//!
//! A checkpoint is a commit under `refs/cozzle/checkpoints/<tab>/<unix ms>`. It is built with a
//! temporary `GIT_INDEX_FILE`, `write-tree` and `commit-tree`, so the user's index, branches, stash and
//! reflog never change. It holds tracked and untracked, not ignored files of the workspace up to
//! `MAX_FILE` bytes. Every git call goes through `workspace::quiet_git`.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::i18n::tr_args;
use crate::workspace::quiet_git;

pub const REF_ROOT: &str = "refs/cozzle/checkpoints";
/// Larger files (usually binaries or build output) are left out of checkpoints.
pub const MAX_FILE: u64 = 5 * 1024 * 1024;
/// A turn that starts this soon after the tab's last checkpoint, with the same files, reuses it.
/// The Claude Code hook and the tab state both report a turn start.
const SAME_TURN_MS: u64 = 30_000;
const SUBJECT: &str = "cozzle checkpoint";
const SUBJECT_RESTORE: &str = "cozzle checkpoint before restore";
const IDENT: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "cozzle"),
    ("GIT_AUTHOR_EMAIL", "cozzle@localhost"),
    ("GIT_COMMITTER_NAME", "cozzle"),
    ("GIT_COMMITTER_EMAIL", "cozzle@localhost"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Checkpoint {
    /// `<tab key>/<unix ms>`, the ref name under `REF_ROOT`.
    pub id: String,
    pub commit: String,
    /// `Tab::key` of the terminal tab, stable across restarts. Older checkpoints carry the tab number.
    pub tab: String,
    pub at_ms: u64,
    /// First line of the prompt that started the turn, when known.
    pub prompt: String,
    /// Taken by a restore, so the restore can be undone.
    pub before_restore: bool,
    /// The user's `HEAD` when it was taken.
    pub head: Option<String>,
}

impl Checkpoint {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "commit": self.commit,
            "tab": self.tab,
            "at_ms": self.at_ms,
            "prompt": self.prompt,
            "before_restore": self.before_restore,
        })
    }
}

/// A file that differs between a checkpoint and now: `A` created since, `D` deleted since, `M` changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub status: char,
    /// Path from the repository top.
    pub path: String,
    /// What a restore sends to the Trash to make room for this file, from the repository top (`unseen`).
    pub unseen: Option<PathBuf>,
}

#[derive(Debug, PartialEq)]
pub struct Restored {
    pub files: usize,
    /// The user committed after the checkpoint: only files were restored, commits stay.
    pub committed_since: bool,
    pub before: Checkpoint,
}

/// The repository top and the workspace folder inside it (`.` at the top). None outside a repository.
struct Repo {
    top: PathBuf,
    prefix: String,
}

fn repo(root: &Path) -> Option<Repo> {
    let top = git(root, &["rev-parse", "--show-toplevel"], &[], None).ok()?;
    let top = PathBuf::from(top.trim()).canonicalize().ok()?;
    let root = root.canonicalize().ok()?;
    let rel = root.strip_prefix(&top).ok()?;
    let prefix = match rel.to_string_lossy().replace('\\', "/") {
        p if p.is_empty() => ".".to_owned(),
        p => p,
    };
    Some(Repo { top, prefix })
}

/// Runs `quiet_git` with extra environment and optional stdin; the output on success.
fn git(
    dir: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    input: Option<&[u8]>,
) -> Result<String, String> {
    let mut command = quiet_git(dir);
    command
        // Never log checkpoint ref updates, even with `core.logAllRefUpdates=always`, and never sign:
        // a cloned repository's config must not pick a program to run.
        .args([
            "-c",
            "core.logAllRefUpdates=false",
            "-c",
            "commit.gpgSign=false",
            "-c",
            "gpg.program=false",
            "-c",
            "gpg.openpgp.program=false",
            "-c",
            "gpg.ssh.program=false",
            "-c",
            "gpg.x509.program=false",
        ])
        .args(args)
        .env("GIT_LITERAL_PATHSPECS", "1")
        .envs(env.iter().copied())
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    if let Some(input) = input {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().ok_or("stdin")?;
        stdin.write_all(input).map_err(|e| e.to_string())?;
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// A temporary index file that is removed when dropped.
struct TempIndex(PathBuf);

impl TempIndex {
    fn new() -> Self {
        // The macOS clock moves in microseconds, so two threads can read the same time.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        Self(std::env::temp_dir().join(format!(
            "cozzle-checkpoint-{}-{nanos}-{number}.index",
            std::process::id()
        )))
    }

    fn env(&self) -> [(&str, &str); 1] {
        [("GIT_INDEX_FILE", self.0.to_str().unwrap_or_default())]
    }
}

impl Drop for TempIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(self.0.with_extension("index.lock"));
    }
}

/// Tree of the workspace files as they are now.
fn snapshot_tree(repo: &Repo) -> Result<String, String> {
    let index = TempIndex::new();
    let real = git(&repo.top, &["rev-parse", "--git-path", "index"], &[], None)
        .map(|p| repo.top.join(p.trim()))
        .ok();
    // Without an index every file is new to Git, and it lists none that it ignores. The last commit tells what it
    // tracks, submodules too.
    let is_from_head = real.as_ref().is_some_and(|real| !real.exists()) && head(repo).is_some();
    if is_from_head {
        git(&repo.top, &["read-tree", "HEAD"], &index.env(), None)?;
    }
    let from_head = index.env();
    let listed = git(
        &repo.top,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            &repo.prefix,
        ],
        if is_from_head { &from_head } else { &[] },
        None,
    )?;
    let mut add = Vec::new();
    let mut drop = Vec::new();
    for path in listed.split('\0').filter(|p| !p.is_empty()) {
        match std::fs::symlink_metadata(repo.top.join(path)) {
            // Submodules and folders are not files.
            Ok(meta) if meta.is_dir() => {}
            Ok(meta) if meta.len() <= MAX_FILE => add.push(path),
            _ => drop.push(path),
        }
    }
    // Start from a copy of the user's index so unchanged files keep their stat data and are not hashed
    // again. Fall back to an empty index (for example while a submodule has a merge conflict).
    for seed in [true, false] {
        let is_ready = seed && is_from_head;
        if !is_ready {
            let _ = std::fs::remove_file(&index.0);
        }
        if seed && !is_ready {
            match &real {
                Some(real) if copy_index(real, &index.0).is_ok() => {}
                _ => continue,
            }
        }
        let env = index.env();
        let mut input = Vec::new();
        for path in &add {
            input.extend_from_slice(path.as_bytes());
            input.push(0);
        }
        // They are folders, so none of the files adds them. First, so that a file in such a place wins.
        let has_submodules = seed || add_submodules(repo, &index).is_ok();
        let added = git(
            &repo.top,
            &["update-index", "--add", "--remove", "-z", "--stdin"],
            &env,
            Some(&input),
        );
        let mut gone = Vec::new();
        for path in &drop {
            gone.extend_from_slice(path.as_bytes());
            gone.push(0);
        }
        let removed = drop.is_empty()
            || git(
                &repo.top,
                &["update-index", "--force-remove", "-z", "--stdin"],
                &env,
                Some(&gone),
            )
            .is_ok();
        if added.is_ok()
            && removed
            && has_submodules
            && let Ok(tree) = git(&repo.top, &["write-tree"], &env, None)
        {
            return Ok(tree.trim().to_owned());
        }
        if !seed {
            return Err(added.err().unwrap_or_default());
        }
    }
    Err(String::new())
}

/// Adds the submodules that the user's index names to `index`. Of one with a merge conflict, our side: its folder is
/// still on that.
fn add_submodules(repo: &Repo, index: &TempIndex) -> Result<(), String> {
    let entries = git(&repo.top, &["ls-files", "--stage", "-z", "--", &repo.prefix], &[], None)?;
    let mut found = std::collections::BTreeMap::new();
    // `<mode> <hash> <stage>`, tab, path.
    for (entry, path) in entries.split('\0').filter_map(|entry| entry.split_once('\t')) {
        let [mode, hash, stage] = entry.split(' ').collect::<Vec<_>>()[..] else { continue };
        if mode == "160000" && (stage == "2" || !found.contains_key(path)) {
            found.insert(path, hash);
        }
    }
    let lines: String = found.iter().map(|(path, hash)| format!("160000 {hash} 0\t{path}\0")).collect();
    git(&repo.top, &["update-index", "-z", "--index-info"], &index.env(), Some(lines.as_bytes())).map(|_| ())
}

/// Copies the index with its own mtime. Git trusts an entry's stat data only when the entry is older
/// than the index file; a copy with a fresh mtime (as on Linux) would hide a same-size edit made within
/// the timestamp granularity of the last index write.
fn copy_index(real: &Path, to: &Path) -> std::io::Result<()> {
    // Read before copying: if the index is rewritten in between, an older mtime only means more rehashing.
    let mtime = std::fs::metadata(real)?.modified()?;
    std::fs::copy(real, to)?;
    std::fs::File::options()
        .write(true)
        .open(to)?
        .set_modified(mtime)
}

fn head(repo: &Repo) -> Option<String> {
    git(
        &repo.top,
        &["rev-parse", "--verify", "-q", "HEAD^{commit}"],
        &[],
        None,
    )
    .ok()
    .map(|h| h.trim().to_owned())
    .filter(|h| !h.is_empty())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// First line of a prompt, clipped for the list.
pub fn first_line(prompt: &str) -> String {
    let line = prompt
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    line.chars().take(120).collect()
}

/// Takes a checkpoint for terminal tab `tab`. `Ok(None)`: the folder is not in a Git repository.
pub fn take(
    root: &Path,
    tab: &str,
    prompt: &str,
    limit: usize,
) -> Result<Option<Checkpoint>, String> {
    take_kind(root, tab, prompt, false, limit)
}

fn take_kind(
    root: &Path,
    tab: &str,
    prompt: &str,
    before_restore: bool,
    limit: usize,
) -> Result<Option<Checkpoint>, String> {
    if !valid_key(tab) {
        return Err(format!("bad tab key: {tab}"));
    }
    let Some(repo) = repo(root) else {
        return Ok(None);
    };
    let tree = snapshot_tree(&repo)?;
    let prompt = first_line(prompt);
    let mut at = now_ms();
    let existing = list_repo(&repo);
    if !before_restore
        && let Some(last) = existing.iter().find(|c| c.tab == tab)
        && at.saturating_sub(last.at_ms) < SAME_TURN_MS
        && tree_of(&repo, &last.commit).as_deref() == Some(tree.as_str())
    {
        // Same turn reported twice: keep one, with the prompt when the second report has it.
        if last.prompt.is_empty() && !prompt.is_empty() {
            delete_refs(&repo, std::slice::from_ref(&last.id))?;
        } else {
            return Ok(Some(last.clone()));
        }
    }
    while existing.iter().any(|c| c.tab == tab && c.at_ms == at) {
        at += 1;
    }
    let head = head(&repo);
    let subject = if before_restore {
        SUBJECT_RESTORE
    } else {
        SUBJECT
    };
    let message = format!("{subject}\n\n{prompt}\n");
    let mut args = vec!["commit-tree", "--no-gpg-sign", tree.as_str()];
    if let Some(h) = &head {
        args.extend(["-p", h.as_str()]);
    }
    let commit = git(&repo.top, &args, &IDENT, Some(message.as_bytes()))?
        .trim()
        .to_owned();
    let id = format!("{tab}/{at}");
    git(
        &repo.top,
        &["update-ref", &format!("{REF_ROOT}/{id}"), &commit, ""],
        &[],
        None,
    )?;
    prune_repo(&repo, limit)?;
    Ok(Some(Checkpoint {
        id,
        commit,
        tab: tab.to_owned(),
        at_ms: at,
        prompt,
        before_restore,
        head,
    }))
}

fn tree_of(repo: &Repo, commit: &str) -> Option<String> {
    git(
        &repo.top,
        &["rev-parse", &format!("{commit}^{{tree}}")],
        &[],
        None,
    )
    .ok()
    .map(|t| t.trim().to_owned())
}

/// Checkpoints of the workspace, newest first. Empty outside a repository.
pub fn list(root: &Path) -> Vec<Checkpoint> {
    repo(root).map(|r| list_repo(&r)).unwrap_or_default()
}

fn list_repo(repo: &Repo) -> Vec<Checkpoint> {
    let Ok(text) = git(
        &repo.top,
        &[
            "for-each-ref",
            "--format=%(refname)%00%(objectname)%00%(parent)%00%(contents:subject)%00%(contents:body)%00",
            REF_ROOT,
        ],
        &[],
        None,
    ) else {
        return Vec::new();
    };
    let mut all: Vec<Checkpoint> = text
        .split("\0\n")
        .filter_map(|record| {
            let mut f = record.trim_start_matches('\n').split('\0');
            let id = f
                .next()?
                .strip_prefix(REF_ROOT)?
                .strip_prefix('/')?
                .to_owned();
            let commit = f.next()?.to_owned();
            let head = f.next().map(str::to_owned).filter(|h| !h.is_empty());
            let subject = f.next()?;
            let prompt = f.next().unwrap_or("").trim().to_owned();
            let (tab, at_ms) = parse_id(&id).map(|(t, at)| (t.to_owned(), at))?;
            Some(Checkpoint {
                id,
                commit,
                tab,
                at_ms,
                prompt,
                before_restore: subject == SUBJECT_RESTORE,
                head,
            })
        })
        .collect();
    all.sort_by(|a, b| b.at_ms.cmp(&a.at_ms).then(b.id.cmp(&a.id)));
    all
}

/// `<tab key>/<unix ms>`: lowercase hex and digits only, so a name from the CLI cannot reach another ref.
pub fn parse_id(id: &str) -> Option<(&str, u64)> {
    let (tab, at) = id.split_once('/')?;
    let digits = !at.is_empty() && at.len() <= 20 && at.bytes().all(|b| b.is_ascii_digit());
    (valid_key(tab) && digits).then_some((tab, at.parse().ok()?))
}

/// A tab key that is safe in a ref name: 1 to 32 lowercase hex characters.
pub fn valid_key(key: &str) -> bool {
    (1..=32).contains(&key.len()) && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Splits a workspace's checkpoints into tab `tab`'s and earlier ones: those of tabs that are no
/// longer open (`open` holds the open tabs' keys), such as before a restart that lost the tab.
pub fn by_tab<'a>(
    list: &'a [Checkpoint],
    tab: &str,
    open: &[&str],
) -> (Vec<&'a Checkpoint>, Vec<&'a Checkpoint>) {
    let mine = list.iter().filter(|c| c.tab == tab).collect();
    let earlier = list
        .iter()
        .filter(|c| c.tab != tab && !open.contains(&c.tab.as_str()))
        .collect();
    (mine, earlier)
}

fn delete_refs(repo: &Repo, ids: &[String]) -> Result<(), String> {
    if ids.is_empty() {
        return Ok(());
    }
    let input: String = ids
        .iter()
        .map(|id| format!("delete {REF_ROOT}/{id}\n"))
        .collect();
    git(
        &repo.top,
        &["update-ref", "--stdin"],
        &[],
        Some(input.as_bytes()),
    )
    .map(|_| ())
}

/// Keeps the newest `limit` checkpoints of the workspace's repository.
fn prune_repo(repo: &Repo, limit: usize) -> Result<(), String> {
    let old: Vec<String> = list_repo(repo)
        .into_iter()
        .skip(limit.max(1))
        .map(|c| c.id)
        .collect();
    delete_refs(repo, &old)
}

fn find(repo: &Repo, id: &str) -> Result<Checkpoint, String> {
    parse_id(id).ok_or_else(|| format!("bad checkpoint id: {id}"))?;
    list_repo(repo)
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| format!("no checkpoint {id}"))
}

/// Files of the workspace that changed since checkpoint `id`.
pub fn changes(root: &Path, id: &str) -> Result<Vec<Change>, String> {
    let repo = repo(root).ok_or("not a Git repository")?;
    let checkpoint = find(&repo, id)?;
    let now = snapshot_tree(&repo)?;
    diff(&repo, &checkpoint.commit, &now)
}

/// Number of changed files since each checkpoint, with one snapshot of now.
pub fn counts(root: &Path, list: &[Checkpoint]) -> Vec<Option<usize>> {
    let Some(repo) = repo(root) else {
        return vec![None; list.len()];
    };
    let Ok(now) = snapshot_tree(&repo) else {
        return vec![None; list.len()];
    };
    list.iter()
        .map(|c| diff(&repo, &c.commit, &now).ok().map(|d| d.len()))
        .collect()
}

fn diff(repo: &Repo, from: &str, to_tree: &str) -> Result<Vec<Change>, String> {
    let text = git(
        &repo.top,
        &[
            "diff-tree",
            "-r",
            "-z",
            "--no-renames",
            "--raw",
            "--no-ext-diff",
            &format!("{from}^{{tree}}"),
            to_tree,
            "--",
            &repo.prefix,
        ],
        &[],
        None,
    )?;
    let mut out = Vec::new();
    let mut fields = text.split('\0');
    let mut submodules = Vec::new();
    // `:<mode before> <mode now> <hash before> <hash now> <status>`, then the path.
    while let (Some(entry), Some(path)) = (fields.next(), fields.next()) {
        if let Some(status) = entry.rsplit(' ').next().and_then(|status| status.chars().next()) {
            let unseen = unseen(&repo.top, path, status, entry.starts_with(":160000 "));
            if entry.starts_with(":000000 160000 ") {
                submodules.push(path);
            }
            out.push(Change { status, path: path.to_owned(), unseen });
        }
    }
    // A submodule that the checkpoint lacks is no file created since: older checkpoints lack those that were there,
    // too. A restore leaves its folder alone, unless the checkpoint has files in that place.
    submodules.retain(|at| !out.iter().any(|c| c.path != *at && Path::new(&c.path).starts_with(at)));
    out.retain(|c| !submodules.contains(&c.path.as_str()));
    Ok(out)
}

/// Restores the workspace files that changed since checkpoint `id`, after taking a checkpoint of now
/// for tab `tab` so the restore can be undone. Files created since go through `trash`, and so does what that
/// checkpoint does not have but the restore would write over; commits and branches stay as they are.
pub fn restore(
    root: &Path,
    id: &str,
    tab: &str,
    limit: usize,
    trash: impl Fn(&Path) -> Result<(), String>,
) -> Result<Restored, String> {
    let repo = repo(root).ok_or("not a Git repository")?;
    let checkpoint = find(&repo, id)?;
    // Keep the target even when the extra checkpoint would push it past the limit.
    let before = take_kind(root, tab, "", true, limit.max(2))?.ok_or("not a Git repository")?;
    // It can stop half way, with files in the Trash already.
    let undo = |error: String| tr_args("app.checkpoints.failed_undo", &[("error", &error), ("id", &before.id)]);
    let files = put_back(&repo, &checkpoint, &before, trash).map_err(undo)?;
    Ok(Restored {
        files,
        committed_since: head(&repo) != checkpoint.head,
        before,
    })
}

/// Makes the files those of `checkpoint`, where `before` has the ones of now. Gives how many changed.
fn put_back(
    repo: &Repo,
    checkpoint: &Checkpoint,
    before: &Checkpoint,
    trash: impl Fn(&Path) -> Result<(), String>,
) -> Result<usize, String> {
    let now = tree_of(repo, &before.commit).ok_or("no snapshot")?;
    let changed = diff(repo, &checkpoint.commit, &now)?;
    let (new, old): (Vec<_>, Vec<_>) = changed.iter().partition(|change| change.status == 'A');
    for change in new {
        trash(&repo.top.join(&change.path))?;
    }
    let mut back = Vec::new();
    for change in old {
        // Gone by now when it stood in the way of an earlier file too, or was a new file: also one that is an old one
        // under a name in other letters.
        if let Some(path) = change.unseen.as_ref().map(|path| repo.top.join(path))
            && std::fs::symlink_metadata(&path).is_ok()
        {
            trash(&path)?;
        }
        back.extend_from_slice(change.path.as_bytes());
        back.push(0);
    }
    if !back.is_empty() {
        // A throwaway index: checkout writes it, and the user's index stays as it was.
        let index = TempIndex::new();
        git(
            &repo.top,
            &[
                "checkout",
                &checkpoint.commit,
                "--pathspec-from-file=-",
                "--pathspec-file-nul",
            ],
            &index.env(),
            Some(&back),
        )?;
    }
    Ok(changed.len())
}

/// What is on the disk where checkout would write `path`, although the snapshot of now does not have it: a file that
/// Git ignores by now or that grew past `MAX_FILE`, or a folder with such files. Looks at the disk only for a path
/// that the snapshot lacks or has as another type. `was_submodule`: checkout leaves a folder there alone.
fn unseen(top: &Path, path: &str, status: char, was_submodule: bool) -> Option<PathBuf> {
    if !matches!(status, 'D' | 'T') {
        return None;
    }
    let mut at = PathBuf::new();
    for part in Path::new(path).components() {
        at.push(part);
        let is_folder = std::fs::symlink_metadata(top.join(&at)).ok()?.is_dir();
        if !is_folder {
            // The snapshot has a file whose type changed.
            return (status == 'D').then_some(at);
        }
    }
    (!was_submodule).then_some(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::Command;

    fn sh(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn repo_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cozzle-ckpt-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        sh(&dir, &["init", "-q", "-b", "main"]);
        sh(&dir, &["config", "user.email", "t@example.com"]);
        sh(&dir, &["config", "user.name", "T"]);
        fs::write(dir.join(".gitignore"), "ignored.txt\n").unwrap();
        fs::write(dir.join("a.txt"), "a1\n").unwrap();
        fs::write(dir.join("gone.txt"), "keep me\n").unwrap();
        sh(&dir, &["add", "."]);
        sh(&dir, &["commit", "-qm", "init"]);
        dir
    }

    /// Everything a checkpoint must leave alone.
    fn user_state(dir: &Path) -> (String, String, String, Vec<u8>) {
        (
            sh(
                dir,
                &[
                    "--no-optional-locks",
                    "status",
                    "--porcelain=v1",
                    "--untracked-files=all",
                ],
            ),
            sh(dir, &["stash", "list"]),
            sh(dir, &["reflog", "show", "HEAD"])
                + &sh(dir, &["for-each-ref", "refs/heads", "refs/stash"]),
            fs::read(dir.join(".git/index")).unwrap(),
        )
    }

    #[test]
    fn snapshot_leaves_index_stash_and_reflog_alone() {
        let dir = repo_dir("snap");
        fs::write(dir.join("a.txt"), "a2\n").unwrap();
        fs::write(dir.join("new.txt"), "new\n").unwrap();
        fs::write(dir.join("ignored.txt"), "secret\n").unwrap();
        fs::write(dir.join("staged.txt"), "s\n").unwrap();
        sh(&dir, &["add", "staged.txt"]);
        let before = user_state(&dir);
        let c = take(&dir, "a7", "Fix the parser\nmore", 50)
            .unwrap()
            .unwrap();
        assert_eq!(user_state(&dir), before);
        assert!(!dir.join(".git/logs/refs/cozzle").exists());
        assert_eq!(c.prompt, "Fix the parser");
        let files = sh(&dir, &["ls-tree", "-r", "--name-only", &c.commit]);
        assert!(files.contains("new.txt") && files.contains("staged.txt"));
        assert!(!files.contains("ignored.txt"));
        assert_eq!(sh(&dir, &["show", &format!("{}:a.txt", c.commit)]), "a2\n");
        // Not on any branch, and listed back.
        assert!(!sh(&dir, &["branch", "-a"]).contains("cozzle"));
        // The Git graph shows only the user's commit.
        assert_eq!(crate::graph::load_max(&dir, 10).unwrap().len(), 1);
        assert_eq!(list(&dir), vec![c]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn restores_modified_deleted_and_new_files() {
        let dir = repo_dir("restore");
        fs::write(dir.join("big.bin"), vec![0u8; MAX_FILE as usize + 1]).unwrap();
        let c = take(&dir, "a1", "turn", 50).unwrap().unwrap();
        assert!(!sh(&dir, &["ls-tree", "-r", "--name-only", &c.commit]).contains("big.bin"));
        fs::write(dir.join("a.txt"), "agent\n").unwrap();
        fs::remove_file(dir.join("gone.txt")).unwrap();
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/made.txt"), "x\n").unwrap();
        let mut got: Vec<(char, String)> = changes(&dir, &c.id)
            .unwrap()
            .into_iter()
            .map(|c| (c.status, c.path))
            .collect();
        got.sort();
        assert_eq!(
            got,
            vec![
                ('A', "sub/made.txt".into()),
                ('D', "gone.txt".into()),
                ('M', "a.txt".into())
            ]
        );
        let index = fs::read(dir.join(".git/index")).unwrap();
        let trashed = std::cell::RefCell::new(Vec::new());
        let done = restore(&dir, &c.id, "a1", 50, |p| {
            trashed.borrow_mut().push(p.to_path_buf());
            fs::remove_file(p).map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(done.files, 3);
        assert!(!done.committed_since && done.before.before_restore);
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "a1\n");
        assert_eq!(
            fs::read_to_string(dir.join("gone.txt")).unwrap(),
            "keep me\n"
        );
        assert_eq!(*trashed.borrow(), vec![dir.join("sub/made.txt")]);
        assert!(dir.join("big.bin").exists());
        assert_eq!(fs::read(dir.join(".git/index")).unwrap(), index);
        // The restore itself can be undone.
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "a1\n");
        restore(&dir, &done.before.id, "a1", 50, |_| Ok(())).unwrap();
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "agent\n");
        let _ = fs::remove_dir_all(&dir);
    }

    /// The checkpoint that a restore takes of now has no file that Git ignores by now and no large one, so that
    /// text would be gone for good.
    #[test]
    fn a_restore_sends_what_no_checkpoint_has_to_the_trash() {
        let dir = repo_dir("unseen");
        for name in ["notes.txt", "grown.txt", "box"] {
            fs::write(dir.join(name), "early\n").unwrap();
        }
        let c = take(&dir, "a1", "turn", 50).unwrap().unwrap();
        fs::write(dir.join(".gitignore"), "ignored.txt\nnotes.txt\nbox/\n").unwrap();
        fs::write(dir.join("notes.txt"), "typed later\n").unwrap();
        let grown = vec![b'x'; MAX_FILE as usize + 1];
        fs::write(dir.join("grown.txt"), &grown).unwrap();
        fs::remove_file(dir.join("box")).unwrap();
        fs::create_dir(dir.join("box")).unwrap();
        fs::write(dir.join("box/deep.txt"), "inner\n").unwrap();
        let bin = dir.with_extension("bin");
        let _ = fs::remove_dir_all(&bin);
        fs::create_dir(&bin).unwrap();
        restore(&dir, &c.id, "a1", 50, |path| {
            fs::rename(path, bin.join(path.file_name().unwrap())).map_err(|e| e.to_string())
        })
        .unwrap();
        for name in ["notes.txt", "grown.txt", "box"] {
            assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), "early\n", "{name}");
        }
        assert_eq!(fs::read_to_string(bin.join("notes.txt")).unwrap(), "typed later\n");
        assert!(fs::read(bin.join("grown.txt")).unwrap() == grown);
        assert_eq!(fs::read_to_string(bin.join("box/deep.txt")).unwrap(), "inner\n");
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&bin);
    }

    /// A repository with the submodule `sub`, which is on the second of three commits of `library`.
    fn with_submodule(name: &str) -> (PathBuf, PathBuf) {
        let (library, dir) = (repo_dir(&format!("{name}-library")), repo_dir(name));
        for text in ["a2\n", "a3\n"] {
            fs::write(library.join("a.txt"), text).unwrap();
            sh(&library, &["commit", "-qam", text]);
        }
        sh(&dir, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", library.to_str().unwrap(), "sub"]);
        sh(&dir, &["-C", "sub", "checkout", "-q", "HEAD~1"]);
        sh(&dir, &["add", "sub"]);
        sh(&dir, &["commit", "-qm", "sub"]);
        (library, dir)
    }

    fn no_trash(path: &Path) -> Result<(), String> {
        Err(format!("{} is nothing for the Trash", path.display()))
    }

    /// `with_submodule`, where a merge stopped on a conflict in `sub`.
    fn with_conflict(name: &str) -> (PathBuf, PathBuf) {
        let (library, dir) = with_submodule(name);
        let from = library.to_str().unwrap();
        sh(&dir, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", from, "other"]);
        sh(&dir, &["commit", "-qm", "other"]);
        sh(&dir, &["switch", "-q", "-c", "side"]);
        sh(&dir, &["-C", "sub", "checkout", "-q", "HEAD~1"]);
        sh(&dir, &["commit", "-qam", "back"]);
        sh(&dir, &["switch", "-q", "main"]);
        sh(&dir, &["-C", "sub", "checkout", "-q", "origin/main"]);
        sh(&dir, &["commit", "-qam", "on"]);
        let merged = Command::new("git").arg("-C").arg(&dir).args(["merge", "side"]).output().unwrap();
        assert!(!merged.status.success() && !sh(&dir, &["ls-files", "--unmerged"]).is_empty());
        (library, dir)
    }

    /// Git cannot write a tree from an index in which a submodule has a conflict.
    #[test]
    fn a_checkpoint_during_a_conflict_in_a_submodule_has_it() {
        let (library, dir) = with_conflict("conflict");
        let c = take(&dir, "a1", "turn", 50).unwrap().unwrap();
        let ours = sh(&dir, &["rev-parse", "HEAD:sub"]);
        assert_eq!(sh(&dir, &["rev-parse", &format!("{}:sub", c.commit)]), ours);
        sh(&dir, &["reset", "-q", "--hard"]);
        fs::write(dir.join("sub/a.txt"), "mine\n").unwrap();
        restore(&dir, &c.id, "a1", 50, no_trash).unwrap();
        assert_eq!(fs::read_to_string(dir.join("sub/a.txt")).unwrap(), "mine\n");
        for dir in [library, dir] {
            let _ = fs::remove_dir_all(&dir);
        }
    }

    /// The index still names the submodule there.
    #[test]
    fn a_checkpoint_during_a_conflict_has_a_file_in_the_place_of_a_submodule() {
        let (library, dir) = with_conflict("conflict-file");
        fs::remove_dir_all(dir.join("other")).unwrap();
        fs::write(dir.join("other"), "mine\n").unwrap();
        let c = take(&dir, "a1", "turn", 50).unwrap().unwrap();
        assert_eq!(sh(&dir, &["cat-file", "-p", &format!("{}:other", c.commit)]).trim(), "mine");
        assert!(sh(&dir, &["ls-tree", &c.commit, "sub"]).starts_with("160000 "));
        for dir in [library, dir] {
            let _ = fs::remove_dir_all(&dir);
        }
    }

    /// The old files belong there, so the submodule makes room for them and the card says so.
    #[test]
    fn a_restore_moves_a_submodule_that_took_the_place_of_files() {
        let (library, dir) = (repo_dir("place-library"), repo_dir("place"));
        fs::create_dir(dir.join("lib")).unwrap();
        fs::write(dir.join("lib/old.txt"), "old\n").unwrap();
        let c = take(&dir, "a1", "turn", 50).unwrap().unwrap();
        fs::remove_dir_all(dir.join("lib")).unwrap();
        sh(&dir, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", library.to_str().unwrap(), "lib"]);
        let listed: Vec<_> = changes(&dir, &c.id).unwrap().into_iter().map(|c| (c.status, c.path)).collect();
        assert!(listed.contains(&('A', "lib".to_owned())) && listed.contains(&('D', "lib/old.txt".to_owned())), "{listed:?}");
        let bin = dir.with_extension("bin");
        let _ = fs::remove_dir_all(&bin);
        fs::create_dir(&bin).unwrap();
        restore(&dir, &c.id, "a1", 50, |path| {
            fs::rename(path, bin.join(path.file_name().unwrap())).map_err(|e| e.to_string())
        })
        .unwrap();
        assert!(bin.join("lib/a.txt").is_file());
        let left: Vec<_> = fs::read_dir(dir.join("lib")).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["old.txt"]);
        for dir in [library, dir, bin] {
            let _ = fs::remove_dir_all(&dir);
        }
    }

    /// Git takes every file for a new one then, and does not list those it ignores.
    #[test]
    fn a_checkpoint_without_an_index_has_what_the_last_commit_tracks() {
        let (library, dir) = with_submodule("no-index");
        fs::write(dir.join("ignored.txt"), "tracked all the same\n").unwrap();
        sh(&dir, &["add", "--force", "ignored.txt"]);
        sh(&dir, &["commit", "-qm", "ignored"]);
        fs::remove_file(dir.join("gone.txt")).unwrap();
        let index = dir.join(".git/index");
        let kept = dir.join(".git/index-kept");
        fs::rename(&index, &kept).unwrap();
        let c = take(&dir, "a1", "turn", 50).unwrap().unwrap();
        assert!(!index.exists(), "the user's index is not made up");
        let files = sh(&dir, &["ls-tree", "-r", "--name-only", &c.commit]);
        assert_eq!(files.lines().collect::<Vec<_>>(), [".gitignore", ".gitmodules", "a.txt", "ignored.txt", "sub"]);
        fs::rename(&kept, &index).unwrap();
        assert!(changes(&dir, &c.id).unwrap().is_empty());
        restore(&dir, &c.id, "a1", 50, no_trash).unwrap();
        for dir in [library, dir] {
            let _ = fs::remove_dir_all(&dir);
        }
    }

    /// Like one from before cozzle kept submodules in every checkpoint.
    #[test]
    fn a_restore_leaves_a_submodule_alone_that_the_checkpoint_lacks() {
        let (library, dir) = with_submodule("lacks");
        sh(&dir, &["rm", "-q", "--cached", "sub"]);
        let c = take(&dir, "a1", "turn", 50).unwrap().unwrap();
        assert!(!sh(&dir, &["ls-tree", "-r", "--name-only", &c.commit]).lines().any(|path| path == "sub"));
        sh(&dir, &["reset", "-q"]);
        fs::write(dir.join("sub/a.txt"), "mine\n").unwrap();
        assert!(changes(&dir, &c.id).unwrap().is_empty());
        restore(&dir, &c.id, "a1", 50, no_trash).unwrap();
        assert_eq!(fs::read_to_string(dir.join("sub/a.txt")).unwrap(), "mine\n");
        for dir in [library, dir] {
            let _ = fs::remove_dir_all(&dir);
        }
    }

    /// Checkout deletes a file to make the folder of a submodule.
    #[test]
    fn a_restore_sends_a_file_in_the_place_of_a_submodule_to_the_trash() {
        let (library, dir) = (repo_dir("library-file"), repo_dir("submodule-file"));
        // Git clones from no verbatim (`\\?\`) path.
        let from = dunce::simplified(&library).to_str().unwrap();
        sh(&dir, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", from, "sub"]);
        sh(&dir, &["commit", "-qm", "sub"]);
        let c = take(&dir, "a1", "turn", 50).unwrap().unwrap();
        sh(&dir, &["rm", "-q", "--cached", "sub"]);
        fs::remove_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join(".gitignore"), "ignored.txt\nsub\n").unwrap();
        fs::write(dir.join("sub"), "mine\n").unwrap();
        let kept = std::cell::RefCell::new(Vec::new());
        restore(&dir, &c.id, "a1", 50, |path| {
            kept.borrow_mut().push(fs::read_to_string(path).map_err(|e| e.to_string())?);
            fs::remove_file(path).map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(*kept.borrow(), ["mine\n"]);
        for dir in [library, dir] {
            let _ = fs::remove_dir_all(&dir);
        }
    }

    /// Files are in the Trash by then, and the checkpoint of before is the way back.
    #[test]
    fn a_restore_that_stops_half_way_names_the_checkpoint_that_undoes_it() {
        let dir = repo_dir("half");
        fs::write(dir.join("notes.txt"), "early\n").unwrap();
        let c = take(&dir, "a1", "turn", 50).unwrap().unwrap();
        fs::write(dir.join(".gitignore"), "ignored.txt\nnotes.txt\n").unwrap();
        fs::write(dir.join("notes.txt"), "typed later\n").unwrap();
        fs::write(dir.join("a.txt"), "agent\n").unwrap();
        for name in ["new1.txt", "new2.txt"] {
            fs::write(dir.join(name), "new\n").unwrap();
        }
        let error = restore(&dir, &c.id, "a1", 50, |path| {
            if path.ends_with("new2.txt") {
                return Err("the Trash is full".into());
            }
            fs::remove_file(path).map_err(|e| e.to_string())
        })
        .unwrap_err();
        let before = list(&dir).into_iter().find(|c| c.before_restore).unwrap();
        assert!(error.contains("the Trash is full") && error.contains(&before.id), "{error}");
        let text = |name: &str| fs::read_to_string(dir.join(name)).unwrap();
        assert_eq!([text("notes.txt"), text("a.txt"), text("new2.txt")], ["typed later\n", "agent\n", "new\n"]);
        restore(&dir, &before.id, "a1", 50, |path| Err(format!("{} stays", path.display()))).unwrap();
        assert_eq!([text("notes.txt"), text("a.txt"), text("new1.txt")], ["typed later\n", "agent\n", "new\n"]);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Git no longer lists the submodule, but its folder is still there with changes of its own.
    #[test]
    fn a_restore_leaves_the_folder_of_a_submodule_alone() {
        let (library, dir) = (repo_dir("library"), repo_dir("submodule"));
        // Git clones from no verbatim (`\\?\`) path.
        let from = dunce::simplified(&library).to_str().unwrap();
        sh(&dir, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", from, "sub"]);
        sh(&dir, &["commit", "-qm", "sub"]);
        let c = take(&dir, "a1", "turn", 50).unwrap().unwrap();
        sh(&dir, &["rm", "-q", "--cached", "sub"]);
        fs::write(dir.join("sub/a.txt"), "mine\n").unwrap();
        restore(&dir, &c.id, "a1", 50, |path| Err(format!("{} is no file of the restore", path.display()))).unwrap();
        assert_eq!(fs::read_to_string(dir.join("sub/a.txt")).unwrap(), "mine\n");
        for dir in [library, dir] {
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn restore_after_a_commit_keeps_the_commit() {
        let dir = repo_dir("commit");
        let c = take(&dir, "a1", "", 50).unwrap().unwrap();
        fs::write(dir.join("a.txt"), "committed\n").unwrap();
        sh(&dir, &["commit", "-qam", "user"]);
        let head = sh(&dir, &["rev-parse", "HEAD"]);
        let done = restore(&dir, &c.id, "a1", 50, |_| Ok(())).unwrap();
        assert!(done.committed_since);
        assert_eq!(sh(&dir, &["rev-parse", "HEAD"]), head);
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "a1\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prunes_to_the_limit_and_merges_a_repeated_turn() {
        let dir = repo_dir("prune");
        for i in 0..4 {
            fs::write(dir.join("a.txt"), format!("{i}\n")).unwrap();
            take(&dir, "a2", &format!("p{i}"), 3).unwrap();
        }
        let kept = list(&dir);
        assert_eq!(
            kept.iter().map(|c| c.prompt.as_str()).collect::<Vec<_>>(),
            ["p3", "p2", "p1"]
        );
        // Same files right after: the hook and the tab state reported one turn.
        let again = take(&dir, "a2", "p3", 3).unwrap().unwrap();
        assert_eq!(again.id, kept[0].id);
        assert_eq!(list(&dir).len(), 3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_temporary_index_has_its_own_name() {
        let start = std::sync::Barrier::new(8);
        let names: Vec<PathBuf> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        (0..2_000).map(|_| TempIndex::new().0.clone()).collect::<Vec<_>>()
                    })
                })
                .collect();
            threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
        });
        let different: std::collections::HashSet<_> = names.iter().collect();
        assert_eq!(different.len(), names.len());
    }

    #[test]
    #[cfg(unix)]
    // git 2.54's commit-tree ignores commit.gpgSign; this fails if any checkpoint call signs (`-S`).
    fn never_runs_the_repositorys_signing_program() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = repo_dir("sign");
        let marker = dir.join("signed-marker");
        let script = dir.join(".git/fake-gpg");
        fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\nexit 1\n", marker.display()),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        sh(&dir, &["config", "commit.gpgSign", "true"]);
        sh(&dir, &["config", "gpg.program", script.to_str().unwrap()]);
        sh(&dir, &["config", "gpg.format", "openpgp"]);
        fs::write(dir.join("a.txt"), "changed\n").unwrap();
        let c = take(&dir, "a1", "turn", 50).unwrap().unwrap();
        restore(&dir, &c.id, "a1", 50, |_| Ok(())).unwrap();
        assert!(!marker.exists(), "the repository's gpg.program ran");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sees_a_same_size_edit_with_the_same_timestamp() {
        let dir = repo_dir("racy");
        // Stands in for a ctime in the same second, which the timestamps below cannot set.
        sh(&dir, &["config", "core.trustctime", "false"]);
        let at = UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let set_mtime = |path: &Path| {
            fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(at)
                .unwrap();
        };
        // The index entry and the index file share one timestamp, so Git must treat the entry as racy.
        set_mtime(&dir.join("a.txt"));
        sh(&dir, &["add", "a.txt"]);
        set_mtime(&dir.join(".git/index"));
        let c = take(&dir, "a1", "", 50).unwrap().unwrap();
        fs::write(dir.join("a.txt"), "a2\n").unwrap();
        set_mtime(&dir.join("a.txt"));
        let got: Vec<String> = changes(&dir, &c.id)
            .unwrap()
            .into_iter()
            .map(|c| c.path)
            .collect();
        assert_eq!(got, ["a.txt"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn skips_a_folder_outside_git() {
        let dir = std::env::temp_dir().join(format!("cozzle-ckpt-plain-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("x.txt"), "x").unwrap();
        // GIT_CEILING_DIRECTORIES is not set here, so the temp folder must not be inside a repository.
        if repo(&dir).is_none() {
            assert_eq!(take(&dir, "a1", "", 50).unwrap(), None);
            assert!(list(&dir).is_empty());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ids_are_hex_keys_and_digits() {
        assert_eq!(parse_id("3/1700000000000"), Some(("3", 1_700_000_000_000)));
        assert_eq!(parse_id("0a9f/12"), Some(("0a9f", 12)));
        for bad in ["", "3", "3/", "../x", "3/1/2", "A/1", "g/1", "3/-1", "3/x"] {
            assert_eq!(parse_id(bad), None, "{bad}");
        }
        assert!(take(Path::new("."), "../x", "", 50).is_err());
    }

    fn at(tab: &str, ms: u64) -> Checkpoint {
        Checkpoint {
            id: format!("{tab}/{ms}"),
            commit: String::new(),
            tab: tab.into(),
            at_ms: ms,
            prompt: String::new(),
            before_restore: false,
            head: None,
        }
    }

    #[test]
    fn closed_tabs_show_as_earlier_never_under_another_tab() {
        // "7" is an old tab number from before restarts; "bb" is a tab that is still open.
        let list = [at("aa", 3), at("7", 2), at("bb", 1), at("cc", 0)];
        let (mine, earlier) = by_tab(&list, "aa", &["aa", "bb"]);
        assert_eq!(mine.iter().map(|c| c.at_ms).collect::<Vec<_>>(), [3]);
        assert_eq!(
            earlier.iter().map(|c| c.tab.as_str()).collect::<Vec<_>>(),
            ["7", "cc"]
        );
    }
}
