//! Stops a Git action that would replace files Git does not track. Git itself refuses that only for files
//! it does not ignore, so an ignored one, such as a local `.env`, would be gone without a word. Git has a
//! switch against it only for `git switch`; for the rest the files it may write are worked out here. What
//! cannot be worked out is refused.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::io::Write as _;
use std::path::Path;
use std::process::Stdio;

use crate::conflicts::Step;
use crate::git_ops::{Op, PullMode, ResetMode, finish};
use crate::i18n::{tr, tr_args};
use crate::workspace as ws_git;

/// For every action that merges: Git would otherwise put a new file of the other side into a folder renamed
/// here, at a path that is not known before.
pub const NO_FOLDER_RENAMES: [&str; 2] = ["-c", "merge.directoryRenames=false"];

/// Path from the top of the repository, as Git holds it, and the blobs the action may put there.
type Incoming = HashMap<Vec<u8>, HashSet<String>>;

/// Stands for the blob of a submodule, which becomes a folder. What is inside such a folder stays.
const SUBMODULE: &str = "submodule";

/// The arguments to run `op` with, after checking it. Fails when it may write over a file that Git does not
/// track, unless the file holds the same already. A pull fetches here and becomes the merge or rebase of
/// the commit that was checked, so that a later push of someone else cannot slip in.
pub fn prepare(root: &Path, op: &Op) -> Result<Vec<String>, String> {
    if let Op::Pull(mode) = op {
        let (op, args) = pull(root, *mode)?;
        check(root, &op)?;
        return Ok(args);
    }
    check(root, op)?;
    let mut args = op.args()?;
    if matches!(op, Op::Checkout(_) | Op::CheckoutDetached(_) | Op::Track(_)) {
        args.insert(1, "--no-overwrite-ignore".into());
    }
    Ok(args)
}

pub fn check(root: &Path, op: &Op) -> Result<(), String> {
    refuse(root, incoming(root, op)?)
}

/// `op` with the commit that the user `allowed` in place of the name it was asked with. Left as they are: what Git
/// does to a branch or tag itself, a new branch, which follows what it is made from, and what takes a stash out of
/// the list, where it goes by its place. `cli_git` looks after some of them.
pub fn only(root: &Path, op: Op, allowed: &str) -> Result<Op, String> {
    let hash = allowed.to_owned();
    Ok(match op {
        Op::Merge(name) => {
            let args = ["rev-parse", "--verify", "--quiet", "--symbolic-full-name", "--end-of-options", &name];
            let full = git(root, &args).unwrap_or_default();
            let kinds = [("refs/heads/", "branch"), ("refs/tags/", "tag"), ("refs/remotes/", "remote-tracking branch")];
            let kind = kinds.into_iter().find(|(place, _)| full.starts_with(place.as_bytes()));
            let what = kind.map_or_else(|| format!("commit '{name}'"), |(_, kind)| format!("{kind} '{name}' of ."));
            merge_of(root, &what, name, hash)?
        }
        Op::Rebase(_) => Op::Rebase(hash),
        Op::CheckoutDetached(_) => Op::CheckoutDetached(hash),
        Op::StashApply(_) => Op::StashApply(hash),
        Op::CherryPick { merge, .. } => Op::CherryPick { hash, merge },
        Op::Revert { merge, .. } => Op::Revert { hash, merge },
        Op::Reset { mode, .. } => Op::Reset { mode, hash },
        Op::Rewrite { kind, message, .. } => Op::Rewrite { kind, hash, message },
        Op::TagAt { name, .. } => Op::TagAt { name, hash },
        Op::AnnotatedTagAt { name, .. } => Op::AnnotatedTagAt { name, hash },
        other => other,
    })
}

/// The merge of the local branch `name` at `commit`.
pub fn merge_of_branch(root: &Path, name: String, commit: String) -> Result<Op, String> {
    merge_of(root, &format!("branch '{name}' of ."), name, commit)
}

/// A merge of `commit` with the message that Git writes for `what`, a line as it notes it after a fetch.
fn merge_of(root: &Path, what: &str, name: String, commit: String) -> Result<Op, String> {
    let mut command = ws_git::git_at(root);
    command.arg("fmt-merge-msg").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    if let Some(mut input) = child.stdin.take() {
        // When Git does not read it, it ends with an error.
        writeln!(input, "{commit}\t\t{what}").ok();
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    let message = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    Ok(Op::MergeCommit { commit, name, message })
}

/// The same for putting back tracked files: something untracked may have taken the place of one.
pub fn check_restore(root: &Path, paths: &[String]) -> Result<(), String> {
    refuse(root, paths.iter().map(|path| (path.trim_end_matches('/').as_bytes().to_vec(), HashSet::new())).collect())
}

/// The same for continuing or leaving out a step of what stopped on a conflict, or going back.
pub fn check_step(root: &Path, kind: Step) -> Result<(), String> {
    refuse(root, step(root, kind)?)
}

/// What the current branch follows: a remote, an address, or `.` for this repository.
pub fn upstream_remote(root: &Path) -> Option<String> {
    let text = |args: &[&str]| git(root, args).ok().map(|out| String::from_utf8_lossy(&out).trim().to_owned());
    let branch = text(&["symbolic-ref", "--quiet", "HEAD"])?;
    text(&["for-each-ref", "--format=%(upstream:remotename)", &branch]).filter(|name| !name.is_empty())
}

/// What `git pull` does after its fetch, for one exact commit.
fn pull(root: &Path, mode: PullMode) -> Result<(Op, Vec<String>), String> {
    let text = |args: &[&str]| git(root, args).map(|out| String::from_utf8_lossy(&out).trim().to_owned());
    // Before the fetch: commits the remote has thrown away since are not replayed.
    let follows = text(&["rev-parse", "--symbolic-full-name", "@{upstream}"]).ok().filter(|name| !name.is_empty());
    let follows = follows.ok_or_else(|| tr("graph.reason.no_upstream").to_owned())?;
    let fork = text(&["merge-base", "--fork-point", &follows, "HEAD"]).ok().filter(|hash| !hash.is_empty());
    let remote = upstream_remote(root).ok_or_else(|| tr("graph.reason.no_upstream").to_owned())?;
    finish(ws_git::git_at(root).args(["fetch", "--no-recurse-submodules", "--", &remote]).env("GIT_TERMINAL_PROMPT", "0").stdin(Stdio::null()).output())?;
    let hash = rev(root, &follows)?;
    let name = follows.strip_prefix("refs/remotes/").or_else(|| follows.strip_prefix("refs/heads/")).unwrap_or(&follows);
    let message = format!("Merge remote-tracking branch '{name}'");
    let args: &[&str] = match (mode, &fork) {
        (PullMode::FfOnly, _) => &["merge", "--ff-only", &hash],
        (PullMode::Merge, _) => &["merge", "--no-edit", "-m", &message, &hash],
        (PullMode::Rebase, Some(fork)) => &["rebase", "--onto", &hash, fork],
        (PullMode::Rebase, None) => &["rebase", &hash],
    };
    let args = args.iter().map(|a| (*a).to_owned()).collect();
    Ok((if mode == PullMode::Rebase { Op::Rebase(hash) } else { Op::Merge(hash) }, args))
}

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    run(root, &args).map(|(out, _)| out)
}

/// Both outputs of a Git that only reads.
fn run(root: &Path, args: &[&OsStr]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let out = ws_git::quiet_git(root).args(args).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok((out.stdout, out.stderr))
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

fn rev(root: &Path, name: &str) -> Result<String, String> {
    let commit = format!("{name}^{{commit}}");
    let out = git(root, &["rev-parse", "--verify", "--quiet", "--end-of-options", &commit]).unwrap_or_default();
    let hash = String::from_utf8_lossy(&out).trim().to_owned();
    if hash.is_empty() { Err(tr_args("graph.error.bad_name", &[("name", &name)])) } else { Ok(hash) }
}

/// The first parent, or None for a first commit.
fn parent(root: &Path, hash: &str) -> Result<Option<String>, String> {
    let line = git(root, &["rev-list", "--max-count=1", "--parents", hash])?;
    Ok(String::from_utf8_lossy(&line).split_whitespace().nth(1).map(str::to_owned))
}

/// What `op` may write into the work tree. Every action decides for itself.
fn incoming(root: &Path, op: &Op) -> Result<Incoming, String> {
    let mut files = Incoming::new();
    match op {
        Op::Checkout(name) => {
            let to = rev(root, &format!("refs/heads/{name}")).or_else(|_| on_a_remote(root, name))?;
            switch(root, &to, &mut files)?;
        }
        Op::CheckoutDetached(to) => switch(root, &rev(root, to)?, &mut files)?,
        Op::Track(name) => switch(root, &rev(root, &format!("refs/remotes/{name}"))?, &mut files)?,
        Op::Reset { mode: ResetMode::Hard, hash } => tree(root, &rev(root, hash)?, &mut files)?,
        // Puts the files back to the last commit. Before the first one Git refuses.
        Op::Stash => tree(root, &rev(root, "HEAD")?, &mut files)?,
        Op::Merge(name) | Op::MergeCommit { commit: name, .. } => merge(root, &rev(root, name)?, &mut files)?,
        Op::Rebase(name) => replay(root, Some(&rev(root, name)?), &mut files)?,
        Op::Rewrite { hash, .. } => {
            let hash = rev(root, hash)?;
            replay(root, parent(root, &hash)?.as_deref(), &mut files)?;
        }
        Op::Pull(_) => return Err("a pull is checked as the merge or rebase it becomes".into()),
        Op::CherryPick { hash, .. } => commit(root, &rev(root, hash)?, Side::New, &mut files)?,
        Op::Revert { hash, .. } => commit(root, &rev(root, hash)?, Side::Old, &mut files)?,
        // Git itself never replaces a file with an untracked one of the stash.
        Op::Pop => commit(root, &rev(root, "stash@{0}")?, Side::New, &mut files)?,
        Op::StashApply(stash) | Op::StashPop(stash) => commit(root, &rev(root, stash)?, Side::New, &mut files)?,
        Op::StashBranch { stash, .. } => {
            switch(root, &rev(root, &format!("{stash}^1"))?, &mut files)?;
            commit(root, &rev(root, stash)?, Side::New, &mut files)?;
        }
        Op::RebaseContinue => return step(root, Step::Continue),
        Op::RebaseAbort => return step(root, Step::Abort),
        // These change only branches, tags, the index or the remote.
        Op::Fetch
        | Op::Push
        | Op::Publish { .. }
        | Op::ForcePush { .. }
        | Op::PushRef { .. }
        | Op::NewBranch(_)
        | Op::BranchAt { .. }
        | Op::TagAt { .. }
        | Op::AnnotatedTagAt { .. }
        | Op::Reset { mode: ResetMode::Soft | ResetMode::Mixed, .. }
        | Op::Rename { .. }
        | Op::DeleteBranch { .. }
        | Op::DeleteTag(_)
        | Op::DeleteRemote { .. }
        | Op::SetUpstream { .. }
        | Op::StashDrop(_) => {}
    }
    Ok(files)
}

fn step(root: &Path, kind: Step) -> Result<Incoming, String> {
    // What is left to do lies in files of the repository.
    if crate::remote::locate(root).is_some() {
        return Err(tr("remote.unsupported").into());
    }
    let state = |name: &str| -> Result<Option<String>, String> {
        let path = git(root, &["rev-parse", "--git-path", name])?;
        let path = root.join(os(path.strip_suffix(b"\n").unwrap_or(&path))?);
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(Some(text.trim().to_owned())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    };
    let mut files = Incoming::new();
    let head = rev(root, "HEAD")?;
    // Skipping puts the files back to it, and so does leaving a merge. Going on keeps what is there.
    if kind != Step::Continue {
        tree(root, &head, &mut files)?;
    }
    for name in ["rebase-merge/orig-head", "rebase-apply/orig-head", "sequencer/head"] {
        let Some(start) = state(name)? else { continue };
        let start = rev(root, &start)?;
        if kind == Step::Abort {
            tree(root, &start, &mut files)?;
        } else if name != "sequencer/head" {
            log(root, &format!("{head}..{start}"), &mut files)?;
        }
    }
    // Put back at the end.
    for name in ["rebase-merge/autostash", "rebase-apply/autostash", "MERGE_AUTOSTASH"] {
        if let Some(stash) = state(name)? {
            commit(root, &rev(root, &stash)?, Side::New, &mut files)?;
        }
    }
    if kind == Step::Abort {
        return Ok(files);
    }
    let mut goes_back = kind == Step::Skip;
    for name in ["rebase-merge/git-rebase-todo", "sequencer/todo"] {
        for line in state(name)?.unwrap_or_default().lines() {
            let mut words = line.split_whitespace();
            let verb = words.next().unwrap_or_default();
            // These name no commit, or one of the branch that is replayed. `exec` is the user's own command.
            const OTHER: [&str; 17] = [
                "", "exec", "x", "break", "b", "drop", "d", "label", "l", "reset", "t", "merge", "m", "update-ref", "u",
                "noop", "#",
            ];
            goes_back |= ["reset", "t", "merge", "m"].contains(&verb);
            if OTHER.contains(&verb) || verb.starts_with('#') {
                continue;
            }
            let hash = words.find(|word| !word.starts_with('-')).unwrap_or_default();
            let hash = rev(root, hash)?;
            commit(root, &hash, Side::New, &mut files)?;
            if verb == "revert" {
                commit(root, &hash, Side::Old, &mut files)?;
            }
        }
    }
    if goes_back && let Some(onto) = state("rebase-merge/onto")? {
        tree(root, &rev(root, &onto)?, &mut files)?;
    }
    Ok(files)
}

/// `git switch <name>` makes the branch from a remote one of that name.
fn on_a_remote(root: &Path, name: &str) -> Result<String, String> {
    let refs = git(root, &["for-each-ref", "--format=%(refname)", "refs/remotes"])?;
    let refs = String::from_utf8_lossy(&refs).into_owned();
    let is_named = |r: &&str| r.strip_prefix("refs/remotes/").and_then(|r| r.split_once('/')).is_some_and(|(_, n)| n == name);
    rev(root, refs.lines().find(is_named).unwrap_or(name))
}

/// Goes from the last commit to another one. Before the first commit everything is new.
fn switch(root: &Path, to: &str, files: &mut Incoming) -> Result<(), String> {
    match rev(root, "HEAD") {
        Ok(head) => changes(root, &head, to, Side::New, files),
        Err(_) => tree(root, to, files),
    }
}

/// What the other side changed since each common commit. The rest stays as it is here.
fn merge(root: &Path, with: &str, files: &mut Incoming) -> Result<(), String> {
    let bases = rev(root, "HEAD").and_then(|head| git(root, &["merge-base", "--all", &head, with])).unwrap_or_default();
    if bases.is_empty() {
        return tree(root, with, files);
    }
    String::from_utf8_lossy(&bases).lines().try_for_each(|base| changes(root, base, with, Side::New, files))
}

/// Goes to the new base, then writes each commit again. Without a base the first commit is written again too.
fn replay(root: &Path, onto: Option<&str>, files: &mut Incoming) -> Result<(), String> {
    let head = rev(root, "HEAD")?;
    // Changes that are put aside for the time leave the last commit behind.
    tree(root, &head, files)?;
    match onto {
        Some(onto) => {
            changes(root, &head, onto, Side::New, files)?;
            log(root, &format!("{onto}..{head}"), files)
        }
        None => log(root, &head, files),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Old,
    New,
}

/// One commit, put on top of the work tree or taken back (`Side::Old`).
fn commit(root: &Path, hash: &str, side: Side, files: &mut Incoming) -> Result<(), String> {
    match parent(root, hash)? {
        Some(parent) => changes(root, &parent, hash, side, files),
        // The first commit. Taking it back only deletes.
        None if side == Side::New => tree(root, hash, files),
        None => Ok(()),
    }
}

/// Every file of a commit.
fn tree(root: &Path, commit: &str, files: &mut Incoming) -> Result<(), String> {
    for entry in git(root, &["ls-tree", "-r", "-z", "--full-tree", commit])?.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        let tab = entry.iter().position(|b| *b == b'\t').ok_or("git ls-tree: unknown output")?;
        let meta = String::from_utf8_lossy(&entry[..tab]).into_owned();
        match meta.split(' ').collect::<Vec<_>>()[..] {
            [_, "commit", _] => add(files, &entry[tab + 1..], SUBMODULE),
            [_, _, blob] => add(files, &entry[tab + 1..], blob),
            _ => return Err("git ls-tree: unknown output".into()),
        }
    }
    Ok(())
}

const RAW: [&str; 6] = ["--raw", "--no-abbrev", "--no-renames", "--no-relative", "--ignore-submodules=none", "-z"];

fn changes(root: &Path, from: &str, to: &str, side: Side, files: &mut Incoming) -> Result<(), String> {
    parse(&git(root, &[&["diff"][..], &RAW, &[from, to, "--"]].concat())?, side, files)
}

/// What each commit of a range changed.
fn log(root: &Path, range: &str, files: &mut Incoming) -> Result<(), String> {
    parse(&git(root, &[&["log", "--no-show-signature", "--format=", "--root"][..], &RAW, &[range, "--"]].concat())?, Side::New, files)
}

/// Reads `:<old mode> <new mode> <old blob> <new blob> <status>`, NUL, `<path>`, NUL. Between two commits
/// there is an empty line.
fn parse(raw: &[u8], side: Side, files: &mut Incoming) -> Result<(), String> {
    let mut parts = raw.split(|b| *b == 0);
    while let Some(meta) = parts.next() {
        let meta = String::from_utf8_lossy(meta);
        let meta = meta.trim_start_matches('\n');
        if meta.is_empty() {
            continue;
        }
        let fields: Vec<&str> = meta.strip_prefix(':').unwrap_or_default().split(' ').collect();
        let ([old_mode, new_mode, old, new, _], Some(path)) = (&fields[..], parts.next()) else {
            return Err("git diff: unknown output".into());
        };
        let (mode, blob) = if side == Side::New { (new_mode, new) } else { (old_mode, old) };
        match *mode {
            // Gone on that side.
            "000000" => {}
            "160000" => add(files, path, SUBMODULE),
            _ => add(files, path, blob),
        }
    }
    Ok(())
}

fn add(files: &mut Incoming, path: &[u8], blob: &str) {
    files.entry(path.to_vec()).or_default().insert(blob.to_owned());
}

/// A path of Git for the system. One it cannot hold is refused.
fn os(path: &[u8]) -> Result<OsString, String> {
    #[cfg(unix)]
    return Ok(<OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(path).to_owned());
    #[cfg(not(unix))]
    return String::from_utf8(path.to_vec()).map(OsString::from).map_err(|e| e.to_string());
}

/// Names what the files would replace: something untracked at their place, below it, or where they need a
/// folder.
fn refuse(root: &Path, mut files: Incoming) -> Result<(), String> {
    // Git looks after the files it tracks. Most of them are, so that little is left to look for. A changed
    // one is looked at: a folder, or a file where its folder was, may have taken its place.
    let list = |more: &[&str]| git(root, &[&["ls-files", "-z", "--full-name"][..], more, &["--", ":/"]].concat());
    let changed = list(&["--modified"])?;
    let changed: HashSet<&[u8]> = changed.split(|b| *b == 0).collect();
    let ignores_case = git(root, &["config", "--type=bool", "--default=false", "--get", "core.ignorecase"])?.starts_with(b"true");
    let key = |path: &[u8]| {
        let path = if cfg!(target_os = "macos") { composed(path) } else { path.to_vec() };
        if ignores_case { String::from_utf8_lossy(&path).to_lowercase().into_bytes() } else { path }
    };
    let mut lost: Vec<Vec<u8>> = Vec::new();
    // `<mode> <blob> <stage>`, tab, path.
    for entry in list(&["--stage"])?.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        let tab = entry.iter().position(|b| *b == b'\t').ok_or("git ls-files: unknown output")?;
        let path = &entry[tab + 1..];
        if entry.starts_with(b"160000 ") {
            // Git lists nothing inside a submodule, and deletes what is there to put a file in its place.
            // ponytail: a commit that holds the files of the submodule itself is refused too, though Git keeps
            // what is there. Comparing each file would tell.
            let here = key(path);
            let is_replaced = files.iter().any(|(p, blobs)| {
                let there = key(p);
                there == here && blobs.iter().any(|b| b != SUBMODULE)
                    || there.strip_prefix(&here[..]).is_some_and(|rest| rest.starts_with(b"/"))
            });
            if is_replaced && is_filled(root, path)? {
                lost.push(path.to_vec());
            }
        }
        if !changed.contains(path) {
            files.remove(path);
        }
    }
    let mut paths: Vec<&Vec<u8>> = files.keys().collect();
    paths.sort();
    // ponytail: the `<path>~<side>` file that Git writes where a file meets a folder is not looked for.
    // Not more than a command line holds.
    for paths in paths.chunks(100) {
        let mut others = others(root, paths, ignores_case, &[])?;
        // A file where a folder is needed. `--directory` does not look into untracked folders.
        let folders: HashSet<Vec<u8>> = paths
            .iter()
            .flat_map(|path| path.iter().enumerate().filter(|(_, b)| **b == b'/').map(|(i, _)| path[..i].to_vec()))
            .collect();
        let folders: Vec<&Vec<u8>> = folders.iter().collect();
        let wanted: HashSet<Vec<u8>> = folders.iter().map(|folder| key(folder)).collect();
        for folders in folders.chunks(100) {
            let found = self::others(root, folders, ignores_case, &["--directory"])?;
            others.extend(found.into_iter().filter(|other| wanted.contains(&key(other))));
            // A repository of its own, which Git names but does not look into.
            let found = self::others(root, folders, ignores_case, &[])?;
            let is_wanted = |other: &Vec<u8>| other.strip_suffix(b"/").is_some_and(|folder| wanted.contains(&key(folder)));
            others.extend(found.into_iter().filter(is_wanted));
        }
        for path in paths {
            let wanted = key(path);
            let is_submodule = files[*path].iter().any(|blob| blob == SUBMODULE) && files[*path].len() == 1;
            for other in &others {
                let there = key(other);
                let is_below = |a: &[u8], b: &[u8]| a.strip_prefix(b).is_some_and(|rest| b.ends_with(b"/") || rest.starts_with(b"/"));
                let is_same = there == wanted && holds(root, other, &files[*path]);
                let is_lost = there == wanted && !is_same || is_below(&there, &wanted) && !is_submodule || is_below(&wanted, &there);
                if is_lost && !lost.contains(other) {
                    lost.push(other.clone());
                }
            }
        }
    }
    if lost.is_empty() {
        return Ok(());
    }
    const SHOWN: usize = 5;
    let name = |path: &Vec<u8>| String::from_utf8_lossy(path).replace(char::is_control, "?");
    let mut names = lost.iter().take(SHOWN).map(name).collect::<Vec<_>>().join(", ");
    if lost.len() > SHOWN {
        names.push_str(&format!(" +{}", lost.len() - SHOWN));
    }
    Err(tr_args("graph.error.would_replace", &[("files", &names)]))
}

/// The name with each accent in its letter. To macOS both ways to write it are one file.
fn composed(path: &[u8]) -> Vec<u8> {
    #[cfg(target_os = "macos")]
    if !path.is_ascii()
        && let Ok(name) = std::str::from_utf8(path)
    {
        return objc2_foundation::NSString::from_str(name).precomposedStringWithCanonicalMapping().to_string().into_bytes();
    }
    path.to_vec()
}

/// Whether a folder holds anything.
fn is_filled(root: &Path, path: &[u8]) -> Result<bool, String> {
    // On a server it is not looked at, so that it counts as filled.
    if crate::remote::locate(root).is_some() {
        return Ok(true);
    }
    let top = git(root, &["rev-parse", "--show-toplevel"])?;
    let folder = Path::new(&os(top.strip_suffix(b"\n").unwrap_or(&top))?).join(os(path)?);
    match std::fs::read_dir(&folder) {
        Ok(mut inside) => Ok(inside.next().is_some()),
        Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => Ok(false),
        Err(e) => Err(format!("{}: {e}", folder.display())),
    }
}

/// The untracked files, ignored ones too, at `paths` and below them.
fn others(root: &Path, paths: &[&Vec<u8>], ignores_case: bool, more: &[&str]) -> Result<Vec<Vec<u8>>, String> {
    let args = [&["ls-files", "--others", "-z", "--full-name"][..], more, &["--"]].concat();
    let mut args: Vec<OsString> = args.into_iter().map(OsString::from).collect();
    for path in paths {
        let mut spec = OsString::from(if ignores_case { ":(top,literal,icase)" } else { ":(top,literal)" });
        spec.push(os(path)?);
        args.push(spec);
        // Git compares only English letters without case, and no two ways to write one letter. The caller
        // compares the rest.
        if let Ok(name) = String::from_utf8(composed(path))
            && (ignores_case || cfg!(target_os = "macos"))
            && !name.is_ascii()
        {
            let any = name.replace(|c: char| !c.is_ascii() || "*?[\\".contains(c), "*");
            // The pattern alone does not match what is below it.
            args.extend([format!(":(top,glob,icase){any}").into(), format!(":(top,glob,icase){any}/**").into()]);
        }
    }
    let args: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
    let (out, said) = run(root, &args)?;
    // A folder it could not read is a warning to Git. Not knowing is no reason to write there.
    if !said.is_empty() {
        return Err(String::from_utf8_lossy(&said).trim().to_owned());
    }
    Ok(out.split(|b| *b == 0).filter(|p| !p.is_empty()).map(<[u8]>::to_vec).collect())
}

/// Whether the file holds one of the blobs already.
fn holds(root: &Path, path: &[u8], blobs: &HashSet<String>) -> bool {
    let hash = os(path).and_then(|path| run(root, &["hash-object".as_ref(), "--".as_ref(), &path]));
    blobs.len() == 1 && hash.is_ok_and(|(out, _)| blobs.contains(String::from_utf8_lossy(&out).trim()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_ui::Repo;
    use crate::conflicts::{self, Operation};
    use crate::git_ops::Rewrite;

    fn git(repo: &Repo, args: &[&str]) -> String {
        repo.git_ok(args).unwrap_or_else(|| panic!("{args:?}"))
    }

    fn write(repo: &Repo, file: &str, text: &str) {
        std::fs::write(repo.work.join(file), text).expect("writes");
    }

    fn mine(repo: &Repo) -> String {
        std::fs::read_to_string(repo.work.join(".env")).expect("reads")
    }

    /// Both ways to run it refuse, and the user's `.env` and the branch stay.
    fn refuses(repo: &Repo, op: &Op) {
        write(repo, ".env", "mine\n");
        let before = git(repo, &["rev-parse", "HEAD"]);
        for result in [crate::git_ops::run(&repo.work, op), conflicts::run(&repo.work, op).0] {
            assert!(result.expect_err("refused").contains(".env"), "{op:?}");
        }
        assert_eq!((mine(repo), git(repo, &["rev-parse", "HEAD"])), ("mine\n".into(), before), "{op:?}");
    }

    /// `main` without `.env` and `a`, which are ignored there; `other` and its commits hold them.
    fn repo(name: &str) -> Repo {
        let repo = Repo::new(name);
        repo.commit("base.txt", "base\n", "base");
        git(&repo, &["switch", "-q", "-c", "other"]);
        repo.commit(".env", "theirs\n", "env");
        std::fs::create_dir(repo.work.join("a")).expect("makes a folder");
        repo.commit("a/b", "b\n", "folder");
        git(&repo, &["push", "-q", "origin", "other"]);
        git(&repo, &["switch", "-q", "main"]);
        repo.commit("main.txt", "main\n", "main");
        std::fs::write(repo.work.join(".git/info/exclude"), ".env\na\n").expect("writes");
        repo
    }

    fn hard(hash: &str) -> Op {
        Op::Reset { mode: ResetMode::Hard, hash: hash.into() }
    }

    fn pick(hash: &str) -> Op {
        Op::CherryPick { hash: hash.into(), merge: false }
    }

    #[test]
    fn what_took_the_place_of_a_tracked_file_stays() {
        let repo = repo("guard-place");
        std::fs::create_dir(repo.work.join("dir")).expect("makes a folder");
        repo.commit("dir/one", "1\n", "folder");
        std::fs::remove_file(repo.work.join("base.txt")).expect("removes");
        std::fs::create_dir(repo.work.join("base.txt")).expect("makes a folder");
        write(&repo, "base.txt/notes", "mine\n");
        for op in [hard("HEAD"), Op::Stash] {
            assert!(check(&repo.work, &op).expect_err("refused").contains("base.txt/notes"), "{op:?}");
        }
        assert!(check_restore(&repo.work, &["base.txt".into()]).expect_err("refused").contains("base.txt/notes"));
        std::fs::remove_dir_all(repo.work.join("base.txt")).expect("removes");
        assert_eq!(check(&repo.work, &hard("HEAD")), Ok(()), "a deleted file comes back");
        std::fs::remove_dir_all(repo.work.join("dir")).expect("removes");
        write(&repo, "dir", "mine\n");
        assert!(check(&repo.work, &hard("HEAD")).expect_err("refused").contains("dir"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn what_lies_below_a_name_with_an_accent_is_found() {
        let repo = Repo::new("guard-below");
        repo.commit("base", "1\n", "base");
        git(&repo, &["config", "core.ignorecase", "true"]);
        git(&repo, &["switch", "-q", "-c", "other"]);
        repo.commit("\u{e9}", "theirs\n", "a file");
        // The same letter, written as a letter and an accent.
        git(&repo, &["config", "core.precomposeunicode", "false"]);
        repo.commit("e\u{301}.txt", "theirs\n", "an accent");
        git(&repo, &["config", "core.precomposeunicode", "true"]);
        git(&repo, &["switch", "-q", "main"]);
        std::fs::write(repo.work.join(".git/info/exclude"), "notes\n*.txt\n").expect("writes");
        let refused = || check(&repo.work, &Op::Merge("other".into())).expect_err("refused");
        for folder in ["\u{e9}", "\u{c9}"] {
            std::fs::create_dir(repo.work.join(folder)).expect("makes a folder");
            write(&repo, &format!("{folder}/notes"), "mine\n");
            assert!(refused().contains("/notes"), "{folder}");
            std::fs::remove_dir_all(repo.work.join(folder)).expect("removes");
        }
        assert_eq!(check(&repo.work, &Op::Merge("other".into())), Ok(()));
        write(&repo, "\u{e9}.txt", "mine\n");
        assert!(refused().contains(".txt"));
    }

    #[test]
    fn a_file_does_not_take_the_place_of_a_submodule() {
        let repo = Repo::new("guard-gitlink");
        repo.commit("base", "1\n", "base");
        let head = git(&repo, &["rev-parse", "HEAD"]);
        git(&repo, &["switch", "-q", "-c", "other"]);
        repo.commit("sub", "a file\n", "a file");
        git(&repo, &["switch", "-q", "-c", "below", "main"]);
        std::fs::create_dir_all(repo.work.join("sub")).expect("makes a folder");
        repo.commit("sub/mine", "theirs\n", "a folder");
        git(&repo, &["switch", "-q", "main"]);
        git(&repo, &["update-index", "--add", "--cacheinfo", &format!("160000,{head},sub")]);
        git(&repo, &["commit", "-q", "-m", "a submodule"]);
        std::fs::create_dir_all(repo.work.join("sub")).expect("makes a folder");
        for to in ["other", "below"] {
            assert_eq!(check(&repo.work, &hard(to)), Ok(()), "{to}: an empty folder holds nothing");
        }
        write(&repo, "sub/mine", "mine\n");
        for op in [hard("other"), hard("below"), Op::Checkout("other".into()), pick("other")] {
            assert!(check(&repo.work, &op).expect_err("refused").contains("sub"), "{op:?}");
        }
        assert_eq!(check(&repo.work, &hard("HEAD")), Ok(()), "a submodule stays one");
        // The same name to a file system without case.
        git(&repo, &["config", "core.ignorecase", "true"]);
        let blob = git(&repo, &["rev-parse", "HEAD:base"]);
        git(&repo, &["update-index", "--force-remove", "sub"]);
        git(&repo, &["update-index", "--add", "--cacheinfo", &format!("100644,{blob},Sub")]);
        let tree = git(&repo, &["write-tree"]);
        git(&repo, &["read-tree", "HEAD"]);
        let renamed = git(&repo, &["commit-tree", &tree, "-p", "HEAD", "-m", "case"]);
        assert!(check(&repo.work, &hard(&renamed)).expect_err("refused").contains("sub"));
    }

    #[test]
    fn going_on_with_a_rebase_looks_at_what_is_left_only() {
        let repo = Repo::new("guard-onto");
        repo.commit("base", "1\n", "base");
        git(&repo, &["switch", "-q", "-c", "onto"]);
        repo.commit(".env", "theirs\n", "env");
        repo.commit("base", "onto\n", "onto");
        git(&repo, &["switch", "-q", "main"]);
        repo.commit("base", "main\n", "main");
        assert!(crate::git_ops::run(&repo.work, &Op::Rebase("onto".into())).is_err(), "stops");
        git(&repo, &["rm", "-q", "--cached", ".env"]);
        std::fs::write(repo.work.join(".git/info/exclude"), ".env\n").expect("writes");
        write(&repo, ".env", "mine\n");
        assert_eq!(check_step(&repo.work, Step::Continue), Ok(()));
        for kind in [Step::Skip, Step::Abort] {
            assert!(check_step(&repo.work, kind).expect_err("refused").contains(".env"), "{kind:?}");
        }
    }

    #[test]
    fn a_folder_renamed_here_gets_no_new_file() {
        let repo = Repo::new("guard-rename");
        std::fs::create_dir(repo.work.join("a")).expect("makes a folder");
        repo.commit("a/one", "1\n", "one");
        git(&repo, &["switch", "-q", "-c", "other"]);
        repo.commit("a/.env", "theirs\n", "env");
        git(&repo, &["switch", "-q", "main"]);
        git(&repo, &["mv", "a", "b"]);
        git(&repo, &["commit", "-q", "-m", "rename"]);
        std::fs::write(repo.work.join(".git/info/exclude"), ".env\n").expect("writes");
        write(&repo, "b/.env", "mine\n");
        let head = git(&repo, &["rev-parse", "HEAD"]);
        for op in [Op::Merge("other".into()), pick("other"), Op::Rebase("other".into())] {
            for run in [|root: &Path, op: &Op| crate::git_ops::run(root, op), |root: &Path, op: &Op| conflicts::run(root, op).0] {
                run(&repo.work, &op).ok();
                assert_eq!(std::fs::read_to_string(repo.work.join("b/.env")).expect("reads"), "mine\n", "{op:?}");
                for left in ["merge", "cherry-pick", "rebase"] {
                    repo.git_ok(&[left, "--abort"]);
                }
                git(&repo, &["reset", "-q", "--hard", &head]);
            }
        }
    }

    #[test]
    fn a_repository_a_submodule_and_other_letters_are_seen() {
        let repo = repo("guard-more");
        let head = git(&repo, &["rev-parse", "HEAD"]);
        git(&repo, &["switch", "-q", "other"]);
        for (dir, file) in [("v", "v/x"), ("", "\u{e9}.txt")] {
            std::fs::create_dir_all(repo.work.join(dir)).expect("makes a folder");
            repo.commit(file, "theirs\n", file);
        }
        git(&repo, &["update-index", "--add", "--cacheinfo", &format!("160000,{},sub", head.trim())]);
        git(&repo, &["commit", "-q", "-m", "sub"]);
        git(&repo, &["switch", "-q", "-f", "main"]);
        let refused = |what: &str| check(&repo.work, &Op::Merge("other".into())).expect_err("refused").contains(what);
        std::fs::remove_dir_all(repo.work.join("sub")).ok();
        std::fs::create_dir(repo.work.join("v")).expect("makes a folder");
        git(&repo, &["init", "-q", "v"]);
        git(&repo, &["-C", "v", "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "own"]);
        write(&repo, "v/mine", "mine\n");
        assert!(refused("v/"));
        std::fs::remove_dir_all(repo.work.join("v")).expect("removes");
        std::fs::create_dir(repo.work.join("sub")).expect("makes a folder");
        write(&repo, "sub/mine", "mine\n");
        assert_eq!(check(&repo.work, &Op::Merge("other".into())), Ok(()), "the folder of a submodule keeps its files");
        std::fs::remove_dir_all(repo.work.join("sub")).expect("removes");
        write(&repo, "sub", "mine\n");
        assert!(refused("sub"));
        git(&repo, &["config", "diff.ignoreSubmodules", "all"]);
        assert!(refused("sub"));
        std::fs::remove_file(repo.work.join("sub")).expect("removes");
        git(&repo, &["config", "core.ignorecase", "true"]);
        write(&repo, "\u{c9}.txt", "mine\n");
        assert!(refused("\u{c9}.txt"));
    }

    #[test]
    fn an_ignored_file_is_never_replaced() {
        let repo = repo("guard-ops");
        git(&repo, &["branch", "-q", "--set-upstream-to=origin/other"]);
        git(&repo, &["update-ref", "refs/remotes/origin/new", "other"]);
        let ops = [
            Op::Checkout("other".into()),
            Op::CheckoutDetached("other".into()),
            Op::Track("origin/new".into()),
            hard("other"),
            Op::Merge("other".into()),
            Op::Rebase("other".into()),
            pick("other^"),
            Op::Pull(PullMode::Merge),
            Op::Pull(PullMode::Rebase),
        ];
        for op in &ops {
            refuses(&repo, op);
        }
        // A file where the other side has a folder, and a folder where it has a file.
        std::fs::remove_file(repo.work.join(".env")).expect("removes");
        write(&repo, "a", "a file\n");
        assert!(check(&repo.work, &ops[0]).expect_err("refused").contains(": a."));
        std::fs::remove_file(repo.work.join("a")).expect("removes");
        std::fs::create_dir(repo.work.join(".env")).expect("makes a folder");
        write(&repo, ".env/x", "x\n");
        assert!(check(&repo.work, &ops[0]).expect_err("refused").contains(".env/x"));
        std::fs::remove_dir_all(repo.work.join(".env")).expect("removes");
        // The same contents, and nothing at all: nothing is lost.
        write(&repo, ".env", "theirs\n");
        for op in &ops[..7] {
            assert_eq!(check(&repo.work, op), Ok(()), "{op:?}");
        }
        git_ops_run(&repo, &pick("other^"));
        assert_eq!(mine(&repo), "theirs\n");
        assert!(check(&repo.work, &Op::Merge("gone".into())).is_err(), "an unknown commit");
    }

    fn git_ops_run(repo: &Repo, op: &Op) {
        crate::git_ops::run(&repo.work, op).unwrap_or_else(|e| panic!("{op:?}: {e}"));
    }

    #[test]
    fn a_file_git_stopped_tracking_is_not_replaced_either() {
        let repo = Repo::new("guard-untracked");
        repo.commit("one.txt", "1\n", "root");
        repo.commit(".env", "old\n", "env");
        git(&repo, &["branch", "old"]);
        write(&repo, ".env", "put aside\n");
        git(&repo, &["stash", "-q"]);
        git(&repo, &["rm", "-q", "--cached", ".env"]);
        write(&repo, ".git/info/exclude", ".env\n");
        // Still in the last commit, so both of these would write it.
        refuses(&repo, &Op::Stash);
        refuses(&repo, &hard("HEAD"));
        git(&repo, &["commit", "-qm", "untrack"]);
        let stash = || "stash@{0}".to_owned();
        for op in [
            Op::Revert { hash: "HEAD".into(), merge: false },
            Op::Rewrite { kind: Rewrite::Drop, hash: "HEAD".into(), message: None },
            Op::Pop,
            Op::StashApply(stash()),
            Op::StashPop(stash()),
            Op::StashBranch { name: "x".into(), stash: stash() },
        ] {
            refuses(&repo, &op);
        }
        // The branch did not touch it since, so a merge does not write it.
        assert_eq!(check(&repo.work, &Op::Merge("old".into())), Ok(()));
        // Changing the first commit writes every commit again.
        let root = git(&repo, &["rev-list", "--max-parents=0", "HEAD"]);
        refuses(&repo, &Op::Rewrite { kind: Rewrite::Reword, hash: root, message: Some("new".into()) });
    }

    #[test]
    fn going_on_and_going_back_keep_it_too() {
        // `side` changes one file, so that each action stops, and adds `.env` in its next commit.
        let repo = Repo::new("guard-steps");
        repo.commit("a.txt", "base\n", "base");
        git(&repo, &["switch", "-q", "-c", "side"]);
        repo.commit("a.txt", "side\n", "side");
        repo.commit(".env", "theirs\n", "env");
        git(&repo, &["switch", "-q", "main"]);
        repo.commit("a.txt", "main\n", "main");
        write(&repo, ".git/info/exclude", ".env\n");
        let stops = |args: &[&str]| assert!(repo.git_ok(args).is_none(), "{args:?} stops");
        let refuses = |op: Operation, step: Step| {
            write(&repo, ".env", "mine\n");
            let result = conflicts::step(&repo.work, op, step).0;
            assert!(result.expect_err("refused").contains(".env"), "{op:?} {step:?}");
            assert_eq!(mine(&repo), "mine\n", "{op:?} {step:?}");
            std::fs::remove_file(repo.work.join(".env")).expect("removes");
        };
        stops(&["cherry-pick", "side~1", "side"]);
        refuses(Operation::CherryPick, Step::Continue);
        refuses(Operation::CherryPick, Step::Skip);
        git(&repo, &["cherry-pick", "--abort"]);
        // Back to a branch that holds it.
        git(&repo, &["switch", "-q", "side"]);
        stops(&["rebase", "main"]);
        refuses(Operation::Rebase, Step::Continue);
        refuses(Operation::Rebase, Step::Skip);
        refuses(Operation::Rebase, Step::Abort);
        write(&repo, ".env", "mine\n");
        for op in [Op::RebaseContinue, Op::RebaseAbort] {
            assert!(crate::git_ops::run(&repo.work, &op).expect_err("refused").contains(".env"), "{op:?}");
        }
        std::fs::remove_file(repo.work.join(".env")).expect("removes");
        conflicts::step(&repo.work, Operation::Rebase, Step::Abort).0.expect("goes back");
        assert_eq!(mine(&repo), "theirs\n");
        // Here the merge and the revert take it out of the index, and going back writes it.
        for (op, args) in [(Operation::Merge, ["merge", "main"]), (Operation::Revert, ["revert", "HEAD~2"])] {
            if op == Operation::Revert {
                repo.commit("a.txt", "later\n", "later");
                git(&repo, &["switch", "-q", "-c", "again"]);
            }
            stops(&args);
            git(&repo, &["rm", "-q", "--cached", ".env"]);
            refuses(op, Step::Abort);
            git(&repo, &["reset", "-q", "--hard"]);
        }
    }

    #[test]
    fn a_pull_merges_the_commit_it_checked() {
        let repo = repo("guard-pull");
        git(&repo, &["push", "-q", "-u", "origin", "main"]);
        let bare = git(&repo, &["remote", "get-url", "origin"]);
        git(&repo, &["push", "-q", &bare, "other~2:refs/heads/side"]);
        let (op, args) = pull(&repo.work, PullMode::Merge).expect("reads");
        let hash = git(&repo, &["rev-parse", "origin/main"]);
        assert_eq!((op, args.last()), (Op::Merge(hash.clone()), Some(&hash)));
        // Someone else's commit arrives, next to one of ours.
        let theirs = repo.work.with_file_name("theirs");
        git(&repo, &["clone", "-q", &bare, &theirs.to_string_lossy()]);
        let at = theirs.to_string_lossy().into_owned();
        std::fs::write(theirs.join("t.txt"), "t\n").expect("writes");
        git(&repo, &["-C", &at, "add", "."]);
        git(&repo, &["-C", &at, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "theirs"]);
        git(&repo, &["-C", &at, "push", "-q"]);
        repo.commit("ours.txt", "o\n", "ours");
        assert!(crate::git_ops::run(&repo.work, &Op::Pull(PullMode::FfOnly)).is_err());
        git_ops_run(&repo, &Op::Pull(PullMode::Merge));
        assert_eq!(git(&repo, &["log", "-1", "--format=%s"]), "Merge remote-tracking branch 'origin/main'");
        git(&repo, &["reset", "-q", "--hard", "HEAD^1"]);
        git_ops_run(&repo, &Op::Pull(PullMode::Rebase));
        assert_eq!(git(&repo, &["log", "-2", "--format=%s"]), "ours\ntheirs");
        // A branch that follows nothing.
        git(&repo, &["branch", "--unset-upstream"]);
        assert!(crate::git_ops::run(&repo.work, &Op::Pull(PullMode::Merge)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn odd_names_and_closed_folders_refuse() {
        use std::os::unix::fs::PermissionsExt as _;
        let repo = Repo::new("guard-odd");
        repo.commit("base.txt", "base\n", "base");
        git(&repo, &["switch", "-q", "-c", "other"]);
        std::fs::create_dir(repo.work.join("a")).expect("makes a folder");
        repo.commit("\nodd ", "theirs\n", "odd");
        repo.commit("a/b", "theirs\n", "folder");
        git(&repo, &["switch", "-q", "main"]);
        write(&repo, ".git/info/exclude", "*odd*\na\n");
        write(&repo, "\nodd ", "mine\n");
        assert!(check(&repo.work, &Op::Checkout("other".into())).expect_err("refused").contains("?odd"));
        std::fs::remove_file(repo.work.join("\nodd ")).expect("removes");
        let dir = repo.work.join("a");
        std::fs::create_dir_all(&dir).expect("makes a folder");
        write(&repo, "a/b", "mine\n");
        let mode = |bits| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(bits)).expect("sets");
        mode(0o000);
        let result = check(&repo.work, &Op::Checkout("other".into()));
        mode(0o755);
        assert!(result.is_err());
        // Bytes that are no text stay the same bytes.
        assert_eq!(os(b"\xff/x").expect("a path").as_encoded_bytes(), b"\xff/x");
        assert!(parse(b"nonsense\0x\0", Side::New, &mut Incoming::new()).is_err());
    }
}
