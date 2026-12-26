//! `cozzle git`: what the Source Control panel, the graph menus and the conflict view do.
//!
//! Every command that changes something waits for the user: it writes files, reaches the remote or at
//! least runs the repository's own hooks and filters. The card shows the branch, commits and files it
//! was asked for, and nothing runs when they moved meanwhile.

use std::path::Path;

use serde_json::{Value, json};

use super::approval::Caller;
use super::commands::{Answer, Args};
use super::*;
use crate::conflicts::{self, Choice, Step};
use crate::git_ops::{self, NameKind, Op, PullMode, ResetMode, Rewrite};
use crate::scm;
use crate::workspace::Change;

#[derive(Clone, Debug, PartialEq)]
enum Job {
    Op(Op),
    /// Files of the status list; empty means every file (`--all`).
    Stage(Vec<String>),
    Unstage(Vec<String>),
    Discard(Vec<String>),
    Commit { message: String, amend: bool },
    /// As the repository is set up: the first push publishes the branch.
    Push,
    ForcePush,
    Pull,
    Sync,
    Ignore(String),
    Init,
    Take(String, Choice),
    Resolved(String),
    Step(Step),
}

/// What a command takes after `git`, for the error of a wrong one.
fn usage(verb: &str) -> Option<&'static str> {
    Some(match verb {
        "stage" | "unstage" | "discard" => "<path>...|--all",
        "commit" => "--message <text> [--amend]",
        "push" => "[--force]",
        "pull" => "[--mode ff-only|rebase|merge]",
        "fetch" | "sync" | "init" | "branches" | "conflicts" | "continue" | "skip" | "abort" => "",
        "switch" => "<branch|commit> [--create|--detach|--track]",
        "branch" | "tag" => "<name> --at <commit>",
        "rename-branch" => "<old> <new>",
        "delete-branch" => "<name> [--force] [--remote <remote>]",
        "delete-tag" => "<name> [--remote <remote>]",
        "push-ref" => "<name> --remote <remote> [--tag]",
        "upstream" => "<branch> <remote-branch>",
        "merge" | "rebase" => "<branch|commit>",
        "cherry-pick" | "revert" => "<commit> [--mainline]",
        "reset" => "<commit> --mode soft|mixed|hard",
        "reword" => "<commit> --message <text>",
        "squash" => "<commit> --message <text>",
        "drop" => "<commit>",
        "stash" => "[apply|pop|drop <stash>] | [branch <stash> <name>]",
        "ignore" | "resolved" => "<path>",
        "resolve" => "<path> --with ours|theirs|both",
        _ => return None,
    })
}

/// Reads the words after `git`. No value may look like an option; `git_ops` refuses those too.
fn parse(args: &Args) -> Result<Job, String> {
    let verb = args.word(1).unwrap_or_default();
    let wrong = || match usage(verb) {
        Some(usage) => format!("git {verb} {usage}"),
        None => format!("unknown command: git {verb}"),
    };
    // An option this would ignore must not stand on the card as if it did something.
    let takes = |flag: &str| {
        let known = usage(verb).unwrap_or_default();
        flag == "--repo" || known.split(|c: char| c != '-' && !c.is_ascii_lowercase()).any(|w| w == flag)
    };
    if let Some(flag) = args.flags.keys().find(|f| !takes(f)) {
        return Err(format!("{flag}? {}", wrong()));
    }
    let flag = |name: &str| args.flags.get(name).map(String::as_str).filter(|v| !v.is_empty());
    let words: Vec<String> = args.words.iter().skip(2).cloned().collect();
    let files = || match (words.is_empty(), args.has("--all")) {
        (true, true) => Ok(Vec::new()),
        (false, false) => Ok(words.clone()),
        _ => Err(wrong()),
    };
    let one = || match words.as_slice() {
        [one] => Ok(one.clone()),
        _ => Err(wrong()),
    };
    let two = || match words.as_slice() {
        [a, b] => Ok((a.clone(), b.clone())),
        _ => Err(wrong()),
    };
    let none = |job: Job| if words.is_empty() { Ok(job) } else { Err(wrong()) };
    let need = |name: &str| flag(name).map(str::to_owned).ok_or_else(wrong);
    let op = match verb {
        "stage" => return files().map(Job::Stage),
        "unstage" => return files().map(Job::Unstage),
        "discard" => return files().map(Job::Discard),
        "commit" => {
            let amend = args.has("--amend");
            let message = flag("--message").unwrap_or_default().trim().to_owned();
            if message.is_empty() && !amend {
                return Err(wrong());
            }
            return none(Job::Commit { message, amend });
        }
        "push" => return none(if args.has("--force") { Job::ForcePush } else { Job::Push }),
        "sync" => return none(Job::Sync),
        "init" => return none(Job::Init),
        "continue" => return none(Job::Step(Step::Continue)),
        "skip" => return none(Job::Step(Step::Skip)),
        "abort" => return none(Job::Step(Step::Abort)),
        "ignore" => return one().map(Job::Ignore),
        "resolved" => return one().map(Job::Resolved),
        "resolve" => {
            let side = match flag("--with") {
                Some("ours") => Choice::Ours,
                Some("theirs") => Choice::Theirs,
                Some("both") => Choice::OursThenTheirs,
                _ => return Err(wrong()),
            };
            return Ok(Job::Take(one()?, side));
        }
        "pull" => match (args.has("--mode"), flag("--mode")) {
            (false, _) => return none(Job::Pull),
            (_, Some("ff-only")) => Op::Pull(PullMode::FfOnly),
            (_, Some("rebase")) => Op::Pull(PullMode::Rebase),
            (_, Some("merge")) => Op::Pull(PullMode::Merge),
            _ => return Err(wrong()),
        },
        "fetch" => return none(Job::Op(Op::Fetch)),
        "switch" => match (args.has("--create"), args.has("--detach"), args.has("--track")) {
            (false, false, false) => Op::Checkout(one()?),
            (true, false, false) => Op::NewBranch(one()?),
            (false, true, false) => Op::CheckoutDetached(one()?),
            (false, false, true) => Op::Track(one()?),
            _ => return Err(wrong()),
        },
        "branch" => Op::BranchAt { name: one()?, hash: need("--at")? },
        "tag" if args.has("--annotate") => Op::AnnotatedTagAt { name: one()?, hash: need("--at")? },
        "tag" => Op::TagAt { name: one()?, hash: need("--at")? },
        "rename-branch" => two().map(|(from, to)| Op::Rename { from, to })?,
        "upstream" => two().map(|(branch, upstream)| Op::SetUpstream { branch, upstream })?,
        "delete-branch" | "delete-tag" => {
            let (name, tag) = (one()?, verb == "delete-tag");
            match flag("--remote") {
                Some(remote) => Op::DeleteRemote { remote: remote.to_owned(), name, tag },
                None if args.has("--remote") => return Err(wrong()),
                None if tag => Op::DeleteTag(name),
                None => Op::DeleteBranch { name, force: args.has("--force") },
            }
        }
        "push-ref" => Op::PushRef { remote: need("--remote")?, name: one()?, tag: args.has("--tag") },
        "merge" => Op::Merge(one()?),
        "rebase" => Op::Rebase(one()?),
        "cherry-pick" => Op::CherryPick { hash: one()?, merge: args.has("--mainline") },
        "revert" => Op::Revert { hash: one()?, merge: args.has("--mainline") },
        "reset" => {
            let mode = match flag("--mode") {
                Some("soft") => ResetMode::Soft,
                Some("mixed") => ResetMode::Mixed,
                Some("hard") => ResetMode::Hard,
                _ => return Err(wrong()),
            };
            Op::Reset { mode, hash: one()? }
        }
        "reword" => Op::Rewrite { kind: Rewrite::Reword, hash: one()?, message: Some(need("--message")?) },
        "squash" => Op::Rewrite { kind: Rewrite::Squash, hash: one()?, message: Some(need("--message")?) },
        "drop" => Op::Rewrite { kind: Rewrite::Drop, hash: one()?, message: None },
        "stash" => match words.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            [] => Op::Stash,
            ["pop"] => Op::Pop,
            ["apply", stash] => Op::StashApply((*stash).to_owned()),
            ["pop", stash] => Op::StashPop((*stash).to_owned()),
            ["drop", stash] => Op::StashDrop((*stash).to_owned()),
            ["branch", stash, name] => Op::StashBranch { name: (*name).to_owned(), stash: (*stash).to_owned() },
            _ => return Err(wrong()),
        },
        _ => return Err(wrong()),
    };
    op.args()?;
    Ok(Job::Op(op))
}

impl Job {
    /// The commit, branch or stash an approval is about. A branch or tag by its full name: a tag named
    /// like the branch would otherwise stand for it.
    fn subject(&self) -> Option<String> {
        let Job::Op(op) = self else { return None };
        match op {
            Op::Checkout(s) | Op::DeleteBranch { name: s, .. } | Op::Rename { from: s, .. } => {
                Some(format!("refs/heads/{s}"))
            }
            Op::DeleteTag(s) => Some(format!("refs/tags/{s}")),
            Op::PushRef { name, tag, .. } => Some(format!("refs/{}/{name}", if *tag { "tags" } else { "heads" })),
            Op::Track(s) | Op::SetUpstream { upstream: s, .. } => Some(format!("refs/remotes/{s}")),
            Op::Pop => Some("stash@{0}".into()),
            Op::Reset { hash: s, .. }
            | Op::Rewrite { hash: s, .. }
            | Op::Rebase(s)
            | Op::Merge(s)
            | Op::BranchAt { hash: s, .. }
            | Op::TagAt { hash: s, .. }
            | Op::AnnotatedTagAt { hash: s, .. }
            | Op::CheckoutDetached(s)
            | Op::CherryPick { hash: s, .. }
            | Op::Revert { hash: s, .. }
            | Op::StashDrop(s)
            | Op::StashApply(s)
            | Op::StashPop(s)
            | Op::StashBranch { stash: s, .. } => Some(s.clone()),
            _ => None,
        }
    }

    /// The changes whose contents it keeps, commits or throws away, for the card and its check.
    fn touches(&self, change: &Change) -> bool {
        match self {
            Job::Op(Op::Reset { mode: ResetMode::Hard, .. } | Op::Stash) => change.staged != '?',
            Job::Op(Op::Reset { mode: ResetMode::Mixed, .. }) => change.in_index(),
            Job::Step(_) => true,
            Job::Take(path, _) | Job::Resolved(path) => change.path == *path,
            _ => false,
        }
    }

    /// `seen`: what the user allowed. A commit is taken from there, not looked up by its name again.
    fn run(self, root: &Path, changes: &[Change], seen: Option<&Seen>) -> Result<String, String> {
        let push = seen.and_then(|seen| seen.push.as_ref());
        match self {
            Job::Op(op) => {
                let new = match &op {
                    Op::NewBranch(n) | Op::BranchAt { name: n, .. } | Op::StashBranch { name: n, .. } => {
                        Some((n, NameKind::Branch))
                    }
                    Op::Rename { to, .. } => Some((to, NameKind::Branch)),
                    Op::TagAt { name, .. } | Op::AnnotatedTagAt { name, .. } => Some((name, NameKind::Tag)),
                    _ => None,
                };
                if let Some((name, kind)) = new {
                    git_ops::check_name(root, name, kind)?;
                }
                if let Some(push) = push {
                    return push.run(root);
                }
                let Some(allowed) = seen.and_then(|seen| seen.subject.as_deref()) else {
                    return conflicts::run(root, &op).0;
                };
                let made = match &op {
                    // A conflict keeps the stash, as in Git.
                    Op::Pop | Op::StashPop(_) => {
                        let (done, _) = match &op {
                            Op::Pop => conflicts::apply(root, allowed),
                            _ => conflicts::run(root, &Op::StashApply(allowed.to_owned())),
                        };
                        let out = done?;
                        return drop_stash(root, allowed).map(|_| out);
                    }
                    Op::StashDrop(_) => return drop_stash(root, allowed),
                    Op::DeleteBranch { name, force: true } => return delete_branch(root, name, allowed),
                    Op::BranchAt { name, .. } => Some(format!("refs/heads/{name}")),
                    _ => None,
                };
                let out = conflicts::run(root, &crate::git_guard::only(root, op, allowed)?).0?;
                if let Some(made) = made {
                    put_on(root, &made, allowed)?;
                }
                Ok(out)
            }
            Job::Stage(_) => scm::stage(root, changes),
            Job::Unstage(_) => scm::unstage(root, changes),
            Job::Discard(_) => scm::discard(root, changes),
            Job::Commit { message, amend } => {
                // Only what the card lists, unlike the panel, which adds every file.
                if !amend && !changes.iter().any(Change::in_index) {
                    scm::stage(root, changes)?;
                }
                scm::commit_staged(root, &message, amend)
            }
            Job::Push | Job::ForcePush => push.ok_or("nothing to push")?.run(root),
            Job::Pull => scm::pull(root),
            Job::Sync => {
                let push = push.ok_or("nothing to push")?;
                let pulled = git_ops::status(root).upstream.map(|_| scm::pull(root)).transpose()?;
                let now = rev(root, "HEAD")?;
                if now == push.hash {
                    return push.run(root);
                }
                // The user allowed one commit. What the pull made of it is another, and asks again.
                let there = push.name.strip_prefix("refs/heads/").map(|b| format!("refs/remotes/{}/{b}", push.remote));
                let has_it = there.is_some_and(|there| rev(root, &there).as_ref() == Ok(&now));
                Ok(if has_it { pulled.unwrap_or_default() } else { PULLED.into() })
            }
            Job::Ignore(path) => scm::ignore(root, &path),
            Job::Init => scm::init(root),
            Job::Take(path, side) => conflicts::take_file(root, &path, side),
            Job::Resolved(path) => conflicts::mark_resolved(root, &path),
            Job::Step(step) => {
                let op = conflicts::load(root).op.ok_or("no merge, rebase, cherry-pick or revert is in progress")?;
                conflicts::step(root, op, step).0
            }
        }
    }
}

/// Puts the branch `made`, which Git made by a name so that it follows what it should, on the `allowed` commit.
fn put_on(root: &Path, made: &str, allowed: &str) -> Result<(), String> {
    let (now, commit) = (rev(root, made)?, rev(root, &format!("{allowed}^{{commit}}"))?);
    if now == commit {
        return Ok(());
    }
    let mut git = crate::workspace::git_at(root);
    git_ops::finish(git.args(["update-ref", made, &commit, &now]).output()).map(|_| ())
}

/// Takes the stash `allowed` out of the list. Git goes by its place there, which can hold another one by then.
fn drop_stash(root: &Path, allowed: &str) -> Result<String, String> {
    let place = crate::as_shown::stash(root, allowed)?;
    let out = git_ops::run(root, &Op::StashDrop(place))?;
    let message = |gone: &str| git_ops::message(root, gone).and_then(|text| text.lines().next().map(str::to_owned));
    bring_back(root, &out, allowed, |gone| {
        ["stash", "store", "-m", &message(gone).unwrap_or_default(), gone].map(str::to_owned).into()
    })
}

/// Deletes the branch `name`, merged or not, that is at the commit `allowed`.
fn delete_branch(root: &Path, name: &str, allowed: &str) -> Result<String, String> {
    let mut git = crate::workspace::git_at(root);
    // Git names the commit in full then.
    git.args(["-c", &format!("core.abbrev={}", allowed.len())]);
    git.args(Op::DeleteBranch { name: name.to_owned(), force: true }.args()?);
    let out = git_ops::finish(git.output())?;
    bring_back(root, &out, allowed, |gone| ["branch", "--no-track", "--", name, gone].map(str::to_owned).into())
}

/// `out` of a Git that took something away and named its commit. When that is not the `allowed` one, runs Git with what
/// `restore` gives for it, and fails. In another language only the words around the commit differ.
fn bring_back(root: &Path, out: &str, allowed: &str, restore: impl Fn(&str) -> Vec<String>) -> Result<String, String> {
    let is_commit = |word: &&str| word.len() == allowed.len() && word.bytes().all(|b| b.is_ascii_hexdigit());
    // The last one: a branch can be called like a commit, and its name comes first.
    let gone = out.split(|c: char| !c.is_ascii_alphanumeric()).rfind(is_commit);
    let Some(gone) = gone.filter(|gone| *gone != allowed) else {
        return Ok(out.to_owned());
    };
    let back = git_ops::finish(crate::workspace::git_at(root).args(restore(gone)).output());
    Err(back.map_or_else(|error| format!("{MOVED}; it took {gone}, which could not be put back: {error}"), |_| MOVED.into()))
}

/// The answer when something is no longer what the card showed.
const MOVED: &str = "the repository changed while the user was asked; try again";

/// The output of a sync that pulled something and has not pushed.
const PULLED: &str = "pulled; the push asks the user again";

/// What a push does, spelled out: a plain `git push` goes where `push.default`, `remote.pushDefault` and the
/// remote's push addresses say, and takes what the branch holds by then.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Push {
    remote: String,
    /// The full name at the remote.
    name: String,
    /// Empty deletes the name there.
    pub hash: String,
    /// The real addresses, after the rules of the config.
    pub urls: Vec<String>,
    /// What a forced push may replace or delete.
    lease: Option<String>,
    /// The branch starts to follow the remote one.
    follows: bool,
}

impl Push {
    /// The branch in front.
    pub fn of_branch(root: &Path, force: bool) -> Result<Self, String> {
        let status = git_ops::status(root);
        let branch = status.branch.ok_or("no branch is checked out")?;
        let chosen = config(root, &format!("branch.{branch}.pushRemote")).or_else(|| config(root, "remote.pushDefault"));
        let (remote, follows) = match (chosen, &status.upstream) {
            (Some(remote), _) => (remote, false),
            (None, None) => (status.remote.ok_or("the repository has no remote")?, true),
            (None, Some(upstream)) => match upstream.split_once('/') {
                Some((remote, name)) if name == branch => (remote.to_owned(), false),
                _ => return Err(format!("the branch follows {upstream}, which has another name; push it from a terminal")),
            },
        };
        let mut push = Self::of_ref(root, &remote, &format!("refs/heads/{branch}"))?;
        push.follows = follows;
        if force {
            let old = rev(root, &format!("refs/remotes/{remote}/{branch}"));
            push.lease = Some(old.map_err(|_| format!("{remote}/{branch} is not known here; use git fetch or git push"))?);
        }
        Ok(push)
    }

    /// `name` is `refs/heads/…` or `refs/tags/…`, the same here and there.
    fn of_ref(root: &Path, remote: &str, name: &str) -> Result<Self, String> {
        Ok(Self {
            remote: remote.to_owned(),
            name: name.to_owned(),
            hash: rev(root, name)?,
            urls: push_urls(root, remote)?,
            lease: None,
            follows: false,
        })
    }

    /// Deletes `name` at the remote. Before the user allows it nothing talks to the remote, so this is what was
    /// fetched last. Of a remote tag nothing is known.
    fn delete(root: &Path, remote: &str, name: &str) -> Result<Self, String> {
        let lease = match name.strip_prefix("refs/heads/") {
            Some(branch) => {
                let held = rev(root, &format!("refs/remotes/{remote}/{branch}"));
                Some(held.map_err(|_| format!("{remote}/{branch} is not known here; use git fetch"))?)
            }
            None => None,
        };
        let urls = push_urls(root, remote)?;
        Ok(Self { remote: remote.to_owned(), name: name.to_owned(), hash: String::new(), urls, lease, follows: false })
    }

    pub fn lines(&self) -> Vec<String> {
        let short = |hash: &str| hash.chars().take(10).collect::<String>();
        let name = self.name.strip_prefix("refs/heads/").unwrap_or(&self.name);
        let old = self.lease.as_deref().map(short);
        let mut lines = match &old {
            Some(old) if self.hash.is_empty() => vec![format!("delete {}/{name} ({old})", self.remote)],
            None if self.hash.is_empty() => vec![format!("delete {}/{name} (commit at the remote not known)", self.remote)],
            _ => vec![format!("push {} → {}/{name}", short(&self.hash), self.remote)],
        };
        lines.extend(self.urls.iter().map(|url| place(url)));
        lines.extend(old.filter(|_| !self.hash.is_empty()).map(|old| format!("replaces {old}")));
        lines
    }

    /// Goes nowhere but to the approved place, with the approved commit.
    pub fn run(&self, root: &Path) -> Result<String, String> {
        if push_urls(root, &self.remote)? != self.urls {
            return Err("the remote changed while the user was asked; try again".into());
        }
        let mut lease = self.lease.clone();
        if self.hash.is_empty() && lease.is_none() {
            lease = Some(git_ops::remote_hash(root, &self.urls[0], &self.name)?);
        }
        let out = git_ops::push_commit(root, &self.remote, &self.hash, &self.name, lease.as_deref())?;
        if let (true, Some(branch)) = (self.follows, self.name.strip_prefix("refs/heads/")) {
            let upstream = format!("{}/{branch}", self.remote);
            git_ops::run(root, &Op::SetUpstream { branch: branch.to_owned(), upstream })?;
        }
        Ok(out)
    }
}

fn config(root: &Path, key: &str) -> Option<String> {
    let out = crate::workspace::quiet_git(root).args(["config", "--get", key]).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned()).filter(|v| out.status.success() && !v.is_empty())
}

/// Where Git fetches from, with `insteadOf` applied: every remote, or `only` one of them.
fn fetch_urls(root: &Path, only: Option<&str>) -> Result<Vec<(String, String)>, String> {
    let read = |args: &[&str]| -> Result<String, String> {
        let out = crate::workspace::quiet_git(root).args(args).output().map_err(|e| e.to_string())?;
        if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).into_owned()) } else { Err("git could not read the remotes".into()) }
    };
    let remotes = read(&["remote"])?;
    let remotes: Vec<&str> = remotes.lines().filter(|r| only.is_none_or(|only| *r == only)).collect();
    if let Some(only) = only.filter(|_| remotes.is_empty()) {
        return Err(format!("the branch follows {}, which is no remote of this repository", place(only)));
    }
    let mut found = Vec::new();
    for remote in remotes {
        // Git would take it for an option, so that its address cannot be shown.
        if remote.starts_with('-') {
            return Err(format!("no such remote: {remote}"));
        }
        let urls = read(&["remote", "get-url", "--all", remote])?;
        found.extend(urls.lines().map(|url| (remote.to_owned(), url.to_owned())));
    }
    Ok(found)
}

/// Where Git sends a push to `remote`, with `pushurl` and `insteadOf` applied. There can be several.
fn push_urls(root: &Path, remote: &str) -> Result<Vec<String>, String> {
    if remote.starts_with('-') {
        return Err(format!("no such remote: {remote}"));
    }
    let args = ["remote", "get-url", "--push", "--all", remote];
    let out = crate::workspace::quiet_git(root).args(args).output().map_err(|e| e.to_string())?;
    let urls: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().map(str::to_owned).collect();
    if out.status.success() && !urls.is_empty() { Ok(urls) } else { Err(format!("no such remote: {remote}")) }
}

/// An address for the card: where it goes, without a user name, password or token.
fn place(url: &str) -> String {
    let after_user = |s: &str| s.rsplit_once('@').map_or(s, |(_, host)| host).to_owned();
    if let Some((scheme, rest)) = url.split_once("://") {
        let rest = rest.split(['?', '#']).next().unwrap_or_default();
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        return format!("{scheme}://{}/{path}", after_user(host));
    }
    match url.split_once(':') {
        Some((host, path)) if !host.contains('/') => format!("{}:{path}", after_user(host)),
        _ => url.to_owned(),
    }
}

/// The listed files a command names. A folder names everything below it.
fn pick(changes: &[Change], wanted: &[String]) -> Result<Vec<Change>, String> {
    let names = |c: &Change, p: &str| {
        let p = p.trim_end_matches('/');
        let path = c.path.trim_end_matches('/');
        path == p || path.strip_prefix(p).is_some_and(|rest| rest.starts_with('/'))
    };
    if let Some(p) = wanted.iter().find(|p| !changes.iter().any(|c| names(c, p))) {
        return Err(format!("{p} is not in `cozzle git status`; give paths from the repository root"));
    }
    Ok(changes
        .iter()
        .filter(|c| wanted.is_empty() || wanted.iter().any(|p| names(c, p)))
        .cloned()
        .collect())
}

/// What the user saw on the card. Anything else by the time they answer refuses the command.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    /// The branch, and how far it is from the one it follows.
    branch: String,
    head: String,
    subject: Option<String>,
    files: Vec<String>,
    push: Option<Push>,
    /// Where a fetch reads from: every remote and its address.
    sources: Vec<(String, String)>,
    /// What is under way and left to do, for a step of it.
    under_way: Vec<String>,
    /// A hash over the index, the listed files and Git's notes of what is under way.
    content: Vec<u8>,
}

/// What is staged and what the files hold. The same list of files can hold something else.
fn content(root: &Path, changes: &[Change]) -> Result<Vec<u8>, String> {
    use sha2::Digest as _;
    if changes.is_empty() {
        return Ok(Vec::new());
    }
    let index = crate::workspace::quiet_git(root)
        .args(["ls-files", "--stage", "-z"])
        .output()
        .map_err(|e| e.to_string())?;
    if !index.status.success() {
        return Err("git could not read the index".into());
    }
    let mut hash = sha2::Sha256::new();
    hash.update(sha2::Sha256::digest(&index.stdout));
    for change in changes {
        let path = root.join(change.path.trim_end_matches('/'));
        match std::fs::symlink_metadata(&path) {
            Ok(_) => hash.update(crate::file_ops::digest(&path, None)?),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => {
                hash.update(b"gone");
            }
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
    }
    Ok(hash.finalize().to_vec())
}

/// What a stopped merge, rebase, cherry-pick or revert still does, `exec` lines too, and a hash of Git's notes.
fn under_way(root: &Path) -> Result<(Vec<String>, Vec<u8>), String> {
    const NOTES: [&str; 7] =
        ["rebase-merge", "rebase-apply", "sequencer", "MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "MERGE_MSG"];
    let op = conflicts::load(root).op.ok_or("no merge, rebase, cherry-pick or revert is in progress")?;
    let (mut lines, mut hash) = (vec![op.label().to_owned()], Vec::new());
    for name in NOTES {
        let path = root.join(git_path(root, name)?);
        if !path.try_exists().map_err(|e| format!("{}: {e}", path.display()))? {
            continue;
        }
        hash.extend(name.as_bytes());
        hash.extend(crate::file_ops::digest(&path, Some(64 << 20))?);
        for todo in ["git-rebase-todo", "todo"].map(|todo| path.join(todo)).iter().filter(|todo| todo.is_file()) {
            let text = std::fs::read_to_string(todo).map_err(|e| e.to_string())?;
            lines.extend(text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).map(str::to_owned));
        }
    }
    Ok((lines, hash))
}

fn git_path(root: &Path, name: &str) -> Result<String, String> {
    let out = crate::workspace::quiet_git(root).args(["rev-parse", "--git-path", name]).output();
    let out = out.map_err(|e| e.to_string())?;
    let path = String::from_utf8(out.stdout).map_err(|e| e.to_string())?.trim_end_matches(['\r', '\n']).to_owned();
    if out.status.success() && !path.is_empty() { Ok(path) } else { Err("git could not name its folder".into()) }
}

/// The last commit. Empty only before the first one.
fn head(root: &Path) -> Result<String, String> {
    rev(root, "HEAD").or_else(|error| {
        let out = crate::workspace::quiet_git(root).args(["symbolic-ref", "-q", "HEAD"]).output().map_err(|e| e.to_string())?;
        let branch = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        let known = crate::workspace::quiet_git(root).args(["show-ref", "--verify", "--quiet", &branch]).output();
        // 1 is "no such branch yet"; anything else is not an answer.
        let is_new = !branch.is_empty() && known.map_err(|e| e.to_string())?.status.code() == Some(1);
        if is_new { Ok(String::new()) } else { Err(error) }
    })
}

/// A hash over everything that is not committed in a work tree.
pub(super) fn uncommitted(root: &Path) -> Result<Vec<u8>, String> {
    content(root, &read_changes(root)?.1)
}

/// The branch and the changes. `read_repo` has no error of its own, but Git always names a branch or says
/// there is none.
fn read_changes(root: &Path) -> Result<(String, Vec<Change>), String> {
    let repo = crate::workspace::read_repo(root, root.to_path_buf());
    if repo.branch.is_empty() { Err("git could not read the status".into()) } else { Ok((repo.branch, repo.changes)) }
}

pub(super) fn rev(root: &Path, name: &str) -> Result<String, String> {
    let out = crate::workspace::quiet_git(root)
        .args(["rev-parse", "--verify", "--quiet", "--end-of-options", name])
        .output()
        .map_err(|e| e.to_string())?;
    let hash = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if out.status.success() && !hash.is_empty() { Ok(hash) } else { Err(format!("git does not know {name}")) }
}

/// Reads the repository for one command: the files it names and what its card shows.
fn look(root: &Path, job: &Job) -> Result<(Vec<Change>, Seen), String> {
    let wanted = match job {
        Job::Stage(w) | Job::Unstage(w) | Job::Discard(w) => Some(w),
        _ => None,
    };
    let (branch, all) = read_changes(root)?;
    let changes = match wanted {
        Some(wanted) => {
            let held: Vec<Change> = all
                .iter()
                .filter(|c| match job {
                    Job::Unstage(_) => c.in_index(),
                    // A conflict is settled with `git resolve`, not by staging its markers.
                    _ => c.in_tree(),
                })
                .cloned()
                .collect();
            let picked = pick(&held, wanted)?;
            if picked.is_empty() {
                return Err("no such change".into());
            }
            picked
        }
        // What is staged, or every change when nothing is.
        None if matches!(job, Job::Commit { .. }) => {
            let (staged, rest): (Vec<_>, Vec<_>) = all.iter().cloned().partition(Change::in_index);
            if staged.is_empty() && !matches!(job, Job::Commit { amend: true, .. }) { rest } else { staged }
        }
        None => all.iter().filter(|c| job.touches(c)).cloned().collect(),
    };
    if matches!(job, Job::Take(..) | Job::Resolved(_)) && changes.is_empty() {
        return Err("no such file in `cozzle git conflicts`; give its path from the repository root".into());
    }
    let subject = job.subject().map(|s| rev(root, &s)).transpose()?;
    // Says so before the user is asked. A pull only knows after it fetched.
    if let Job::Op(op) = job
        && !matches!(op, Op::Pull(_))
    {
        crate::git_guard::check(root, op)?;
    }
    let push = match job {
        Job::Push | Job::Sync => Some(Push::of_branch(root, false)?),
        Job::ForcePush => Some(Push::of_branch(root, true)?),
        Job::Op(Op::PushRef { remote, name, tag }) => {
            Some(Push::of_ref(root, remote, &format!("refs/{}/{name}", if *tag { "tags" } else { "heads" }))?)
        }
        Job::Op(Op::DeleteRemote { remote, name, tag }) => {
            Some(Push::delete(root, remote, &format!("refs/{}/{name}", if *tag { "tags" } else { "heads" }))?)
        }
        _ => None,
    };
    let sources = match job {
        Job::Op(Op::Fetch) => fetch_urls(root, None)?,
        // The one that the pull fetches from. A branch that follows nothing is not pulled.
        Job::Op(Op::Pull(_)) | Job::Pull | Job::Sync => match crate::git_guard::upstream_remote(root) {
            Some(remote) => fetch_urls(root, Some(&remote))?,
            None => Vec::new(),
        },
        _ => Vec::new(),
    };
    let (under_way, notes) = match job {
        Job::Step(_) => under_way(root)?,
        _ => Default::default(),
    };
    let status = git_ops::status(root);
    let seen = Seen {
        branch: match (status.branch, status.upstream) {
            (Some(b), Some(u)) => format!("{b} · {u} ↑{} ↓{}", status.ahead, status.behind),
            (b, _) => b.unwrap_or(branch),
        },
        head: head(root)?,
        subject,
        push,
        sources,
        under_way,
        content: [content(root, &changes)?, notes].concat(),
        files: changes.iter().map(|c| format!("{}: {}", c.label(), c.path)).collect(),
    };
    Ok((changes, seen))
}

/// The card's lines: the command, then where and on which commit it runs.
fn lines(command: &str, root: &Path, seen: &Seen) -> Vec<String> {
    let short = |hash: &str| hash.chars().take(10).collect::<String>();
    let mut lines = vec![command.to_owned(), root.display().to_string()];
    lines.push(format!("{} · {}", seen.branch, short(&seen.head)));
    lines.extend(seen.subject.as_deref().map(|s| format!("→ {}", short(s))));
    lines.extend(seen.push.iter().flat_map(Push::lines));
    lines.extend(seen.sources.iter().map(|(remote, url)| format!("from {remote} {}", place(url))));
    lines.extend(seen.under_way.iter().cloned());
    lines.extend(seen.files.iter().cloned());
    lines
}

fn conflict_json(root: &Path) -> Value {
    let state = conflicts::load(root);
    json!({
        "operation": state.op.map(conflicts::Operation::label),
        "step": state.step.map(|(now, all)| format!("{now}/{all}")),
        "files": state.files.iter()
            .map(|f| json!({ "path": f.path, "conflict": f.kind.label(), "hunks": f.hunks }))
            .collect::<Vec<_>>(),
    })
}

/// The repository `--repo` names, or the only one.
fn locate(root: &Path, picked: Option<&str>) -> Result<PathBuf, String> {
    let repos = crate::workspace::find_repos(root);
    let rels: Vec<String> = repos.iter().map(|r| crate::workspace::rel_path(root, r)).collect();
    match picked {
        Some(rel) => rels.iter().position(|r| r == rel).map(|i| repos[i].clone()),
        None if repos.len() == 1 => repos.first().cloned(),
        None => None,
    }
    .ok_or_else(|| match repos.is_empty() {
        true => "no Git repository here; `cozzle git init` makes one".into(),
        false => format!("pass --repo with one of: {}", rels.join(", ")),
    })
}

impl CozzleApp {
    /// Every `git` command but `status` and `log`. `me` is the tab the caller proved to be: a command
    /// that only names a tab (`caller`) must not change another project's repository, but may read.
    pub(super) fn git_action(
        &mut self,
        args: &Args,
        caller: Option<(usize, usize)>,
        me: Option<(usize, usize)>,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let verb = args.word(1).unwrap_or_default();
        let reads = matches!(verb, "branches" | "conflicts");
        if me.is_none() && !reads {
            return Answer::Now(Err(super::cli_access::NO_TAB.into()));
        }
        let ws = self.workspaces[self.caller_workspace(me.or(caller))].root.clone();
        let picked = args.flags.get("--repo").map(|r| r.trim_end_matches('/').to_owned());
        if reads {
            let branches = verb == "branches";
            cx.background_spawn(async move {
                let found = locate(&ws, picked.as_deref());
                let out = found.map(|root| if branches { json!(scm::branches(&root)) } else { conflict_json(&root) });
                reply.try_send(out).ok();
            })
            .detach();
            return Answer::Later;
        }
        let job = match parse(args) {
            Ok(job) => job,
            Err(error) => return Answer::Now(Err(error)),
        };
        let place = match &job {
            Job::Op(op) => conflicts::check_place(&ws, op),
            Job::Step(_) | Job::Take(..) | Job::Resolved(_) => conflicts::check_local(&ws),
            _ => Ok(()),
        };
        if let Err(error) = place {
            return Answer::Now(Err(error));
        }
        let caller = Caller::now(self.caller_id(me));
        let agent = self.asker(caller.tab(), cx);
        // The exact words, as the user would type them.
        let command = {
            let flags = args.flags.iter().map(|(k, v)| format!("{k} {v}").trim().to_owned());
            args.words.iter().cloned().chain(flags).collect::<Vec<_>>().join(" ")
        };
        self.ask_git(job, command, ws, picked, agent, caller, reply, window, cx);
        Answer::Later
    }

    /// Shows the card for `job` and runs it once the user allows it.
    #[allow(clippy::too_many_arguments)]
    fn ask_git(
        &mut self,
        job: Job,
        command: String,
        ws: PathBuf,
        picked: Option<String>,
        agent: String,
        caller: Caller,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let what = command.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
        let at = (ws.clone(), picked.clone());
        cx.spawn_in(window, async move |this, cx| {
            let look_job = job.clone();
            let found = cx
                .background_spawn(async move {
                    if look_job == Job::Init {
                        if crate::workspace::repo_top(&ws).is_some() {
                            return Err("already a Git repository".to_owned());
                        }
                        return Ok((ws, None));
                    }
                    let root = locate(&ws, picked.as_deref())?;
                    let seen = look(&root, &look_job)?;
                    Ok((root, Some(seen)))
                })
                .await;
            let (root, seen) = match found {
                Ok(found) => found,
                Err(error) => {
                    reply.try_send(Err(error)).ok();
                    return;
                }
            };
            this.update_in(cx, |this, window, cx| {
                let seen = seen.map(|(_, seen)| seen);
                let title = tr_args("app.ask.card_action", &[("agent", &agent)]);
                let lines = match &seen {
                    Some(seen) => lines(&command, &root, seen),
                    None => vec![command.clone(), root.display().to_string()],
                };
                this.ask_first(what, title, lines, caller.clone(), reply, window, cx, move |this, reply, window, cx| {
                    let reply = reply.clone();
                    let (done, after) = smol::channel::bounded(1);
                    this.run_git_job(job, command, root, seen, agent.clone(), &caller, done, cx);
                    cx.spawn_in(window, async move |this, cx| {
                        let Ok(out) = after.recv().await else { return };
                        if !out.as_ref().is_ok_and(|out| out["output"] == PULLED) {
                            reply.try_send(out).ok();
                            return;
                        }
                        this.update_in(cx, |this, window, cx| {
                            this.ask_git(Job::Push, "git push".into(), at.0, at.1, agent, caller, reply, window, cx);
                        })
                        .ok();
                    })
                    .detach();
                    Answer::Later
                });
            })
            .ok();
        })
        .detach();
    }

    /// Runs it as the panel does: one at a time per repository, and the lists read again after it.
    #[allow(clippy::too_many_arguments)]
    fn run_git_job(
        &mut self,
        job: Job,
        command: String,
        root: PathBuf,
        approved: Option<Seen>,
        agent: String,
        caller: &Caller,
        reply: crate::ipc::Reply,
        cx: &mut Context<Self>,
    ) {
        if self.git_busy.contains(&root) {
            reply.try_send(Err("another git action is running in this repository; try again".into())).ok();
            return;
        }
        let verb = command.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
        caller.record(Some(&root), "cli.git", json!({ "command": verb }));
        let title = tr_args("app.alert.agent_action", &[("agent", &agent)]);
        self.push_alert(Some(crate::notify::Target::Git(root.clone())), title, super::approval::card_text(&command), false);
        // Any other command that fails has its own reason, also while a conflict is open.
        let may_stop = matches!(job, Job::Op(_) | Job::Pull | Job::Sync | Job::Step(_));
        let work = move |root: &Path| {
            let done = (|| {
                let changes = if job == Job::Init { Vec::new() } else { look_again(root, &job, approved.as_ref())? };
                job.run(root, &changes, approved.as_ref())
            })();
            let stopped = conflict_json(root);
            let stopped = Some(stopped).filter(|s| s["files"].as_array().is_some_and(|f| !f.is_empty()));
            let out = match (&done, stopped) {
                (Ok(out), None) => Ok(json!({ "done": true, "output": out })),
                (Ok(out), Some(c)) => Ok(json!({ "done": true, "output": out, "conflicts": c })),
                // A stop on a conflict is a state to work on, not a failure.
                (Err(error), Some(c)) if may_stop => Ok(json!({ "done": false, "output": error, "conflicts": c })),
                (Err(error), _) => Err(error.clone()),
            };
            reply.try_send(out).ok();
            done
        };
        self.run_git_quiet(root, work, cx);
    }
}

/// The files to work on now, when nothing the user approved has moved.
fn look_again(root: &Path, job: &Job, approved: Option<&Seen>) -> Result<Vec<Change>, String> {
    let (changes, now) = look(root, job)?;
    match approved {
        Some(seen) if *seen != now => Err(MOVED.into()),
        _ => Ok(changes),
    }
}

#[cfg(test)]
mod tests {
    use super::{Args, Job, parse};

    fn job(line: &str) -> Result<Job, String> {
        let words: Vec<String> = line.split(' ').map(str::to_owned).collect();
        parse(&Args::parse(&words))
    }

    #[test]
    fn understands_what_the_panel_and_the_graph_do() {
        for line in [
            "git discard a.txt",
            "git discard --all",
            "git commit --message x --amend",
            "git commit --amend",
            "git push",
            "git push --force",
            "git sync",
            "git push-ref v1 --remote origin --tag",
            "git delete-branch x",
            "git delete-branch x --remote origin",
            "git delete-tag v1",
            "git reset HEAD~1 --mode soft",
            "git reset HEAD~1 --mode hard",
            "git rebase main",
            "git merge main",
            "git reword abc --message x",
            "git squash abc --message x",
            "git drop abc",
            "git stash drop stash@{0}",
            "git skip",
            "git abort",
            "git stage a.txt b",
            "git unstage --all",
            "git commit --message x",
            "git fetch",
            "git pull",
            "git pull --mode rebase",
            "git switch main",
            "git switch x --create",
            "git branch x --at abc",
            "git tag v1 --at abc",
            "git rename-branch a b",
            "git upstream a origin/a",
            "git cherry-pick abc --mainline",
            "git revert abc",
            "git stash",
            "git stash pop",
            "git stash apply stash@{0}",
            "git stash branch stash@{0} x",
            "git continue",
            "git resolve a.txt --with ours",
            "git resolved a.txt",
            "git ignore a.txt",
            "git init",
        ] {
            assert!(job(line).is_ok(), "{line}");
        }
    }

    #[test]
    fn a_push_address_shows_its_place_and_no_secret() {
        use super::place;
        for (url, shown) in [
            ("https://me:token@example.com/a/b.git", "https://example.com/a/b.git"),
            ("https://me:t@ken@example.com:8443/a/b.git?key=s#x", "https://example.com:8443/a/b.git"),
            ("ssh://git@example.com/a/b", "ssh://example.com/a/b"),
            ("git@example.com:a/b.git", "example.com:a/b.git"),
            ("/srv/a@b/c.git", "/srv/a@b/c.git"),
        ] {
            assert_eq!(place(url), shown);
        }
    }

    /// `exec` lines of a rebase run programs, and the file with them can change while the user is asked.
    #[test]
    fn a_step_is_tied_to_what_is_left_to_do() {
        let repo = crate::app::test_ui::Repo::new("cli-git-step");
        let run = |args: &[&str]| repo.git_ok(args).unwrap_or_else(|| panic!("{args:?}"));
        repo.commit("a.txt", "one\n", "first");
        repo.commit("a.txt", "two\n", "second");
        let step = job("git continue").expect("parses");
        assert!(super::look(&repo.work, &step).is_err(), "nothing is under way");
        run(&["-c", "sequence.editor=echo break >", "rebase", "-q", "-i", "HEAD~1"]);
        let todo = repo.work.join(".git/rebase-merge/git-rebase-todo");
        std::fs::write(&todo, "exec make one\n").expect("writes");
        let (_, seen) = super::look(&repo.work, &step).expect("reads");
        assert!(super::lines("git continue", &repo.work, &seen).contains(&"exec make one".to_owned()));
        std::fs::write(&todo, "exec make two\n").expect("writes");
        assert!(super::look_again(&repo.work, &step, Some(&seen)).unwrap_err().contains("changed"));
        run(&["rebase", "--abort"]);
    }

    /// A name can stand for another commit by the time Git reads it.
    #[test]
    fn a_command_acts_on_the_commit_that_was_allowed() {
        let repo = crate::app::test_ui::Repo::new("cli-git-allowed");
        let run = |args: &[&str]| repo.git_ok(args).unwrap_or_else(|| panic!("{args:?}"));
        run(&["config", "branch.autoSetupMerge", "true"]);
        repo.commit("a.txt", "one\n", "first");
        run(&["switch", "-q", "-c", "side"]);
        repo.commit("b.txt", "allowed\n", "allowed");
        let allowed = run(&["rev-parse", "HEAD"]);
        repo.commit("c.txt", "late\n", "late");
        let late = run(&["rev-parse", "HEAD"]);
        run(&["switch", "-q", "-c", "here", "main"]);
        repo.commit("d.txt", "here\n", "here");
        let here = run(&["rev-parse", "HEAD"]);
        let move_to = |hash: &str| {
            for name in ["refs/heads/side", "refs/remotes/origin/side"] {
                run(&["update-ref", name, hash]);
            }
        };
        for (line, made) in [
            ("git merge side", "HEAD"),
            ("git merge origin/side", "HEAD"),
            ("git rebase side", "HEAD"),
            ("git cherry-pick side", "HEAD"),
            ("git reset side --mode hard", "HEAD"),
            ("git switch side --detach", "HEAD"),
            ("git tag made --at side", "refs/tags/made"),
            ("git branch made --at origin/side", "refs/heads/made"),
        ] {
            run(&["switch", "-q", "-C", "here", &here]);
            move_to(&allowed);
            let job = job(line).expect("parses");
            let (changes, seen) = super::look(&repo.work, &job).expect("reads");
            move_to(&late);
            job.run(&repo.work, &changes, Some(&seen)).expect(line);
            let files = run(&["ls-tree", "--name-only", made]);
            assert!(files.contains("b.txt") && !files.contains("c.txt"), "{line}: {files}");
            let message = match line {
                "git merge side" => "Merge branch 'side' into here",
                "git merge origin/side" => "Merge remote-tracking branch 'origin/side' into here",
                _ => continue,
            };
            assert_eq!(run(&["log", "-1", "--format=%s"]), message);
        }
        assert_eq!(run(&["for-each-ref", "--format=%(upstream:short)", "refs/heads/made"]), "origin/side");
        // The newest stash is at the same place as the one before it was.
        let stash = |text: &str| {
            std::fs::write(repo.work.join("a.txt"), text).expect("writes");
            run(&["stash", "-q"]);
        };
        stash("allowed\n");
        let job = job("git stash apply stash@{0}").expect("parses");
        let (changes, seen) = super::look(&repo.work, &job).expect("reads");
        stash("late\n");
        job.run(&repo.work, &changes, Some(&seen)).expect("applies");
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).expect("reads"), "allowed\n");
    }

    /// Git takes a stash by its place and a branch by its name, and says afterwards what it took.
    #[test]
    fn what_was_not_allowed_to_go_comes_back() {
        let repo = crate::app::test_ui::Repo::new("cli-git-back");
        let run = |args: &[&str]| repo.git_ok(args).unwrap_or_else(|| panic!("{args:?}"));
        repo.commit("a.txt", "one\n", "first");
        let stash = |text: &str| {
            std::fs::write(repo.work.join("a.txt"), text).expect("writes");
            run(&["stash", "-q"]);
            run(&["rev-parse", "stash@{0}"])
        };
        let list = || run(&["stash", "list", "--format=%H"]);
        let text = || std::fs::read_to_string(repo.work.join("a.txt")).expect("reads");
        for (line, after) in [("git stash drop stash@{0}", "one\n"), ("git stash pop stash@{0}", "allowed\n"), ("git stash pop", "allowed\n")] {
            let allowed = stash("allowed\n");
            let job = job(line).expect("parses");
            let (changes, seen) = super::look(&repo.work, &job).expect("reads");
            assert_eq!(seen.subject.as_ref(), Some(&allowed));
            let late = stash("late\n");
            job.run(&repo.work, &changes, Some(&seen)).expect(line);
            assert_eq!((list(), text().as_str()), (late, after), "{line}");
            run(&["stash", "clear"]);
            run(&["checkout", "-q", "--", "a.txt"]);
        }
        // Another one took its place at the last moment.
        let (allowed, late) = (stash("allowed\n"), stash("late\n"));
        let out = run(&["stash", "drop", "stash@{0}"]);
        let restore = |gone: &str| ["stash", "store", "-m", "late", gone].map(str::to_owned).into();
        assert_eq!(super::bring_back(&repo.work, &out, &allowed, restore), Err(super::MOVED.to_owned()));
        assert_eq!(list(), format!("{late}\n{allowed}"));
        assert_eq!(super::bring_back(&repo.work, &out, &late, restore), Ok(out.clone()));
        // A branch that went on after the card.
        run(&["switch", "-q", "-c", "side"]);
        repo.commit("b.txt", "allowed\n", "allowed");
        run(&["switch", "-q", "main"]);
        let job = || job("git delete-branch side --force").expect("parses");
        let (changes, seen) = super::look(&repo.work, &job()).expect("reads");
        let later = run(&["commit-tree", "side^{tree}", "-p", "side", "-m", "late"]);
        run(&["update-ref", "refs/heads/side", &later]);
        assert_eq!(job().run(&repo.work, &changes, Some(&seen)), Err(super::MOVED.to_owned()));
        assert_eq!(run(&["rev-parse", "refs/heads/side"]), later);
        let (changes, seen) = super::look(&repo.work, &job()).expect("reads");
        job().run(&repo.work, &changes, Some(&seen)).expect("deletes what was allowed");
        assert!(repo.git_ok(&["rev-parse", "--verify", "-q", "refs/heads/side"]).is_none());
    }

    #[test]
    fn a_push_keeps_the_approved_commit_and_place() {
        use super::Push;
        use crate::app::test_ui::Repo;
        let repo = Repo::new("cli-git-exact");
        let run = |args: &[&str]| repo.git_ok(args).unwrap_or_else(|| panic!("{args:?}"));
        repo.commit("a.txt", "one\n", "first");
        let seen = Push::of_branch(&repo.work, false).expect("reads");
        // A commit made while the user was asked stays here.
        repo.commit("a.txt", "two\n", "second");
        seen.run(&repo.work).expect("pushes");
        assert!(run(&["ls-remote", "origin", "refs/heads/main"]).starts_with(&seen.hash));
        assert_eq!(run(&["rev-parse", "--abbrev-ref", "@{upstream}"]), "origin/main");
        // Any rule of the config that sends it elsewhere stops it.
        let bare = run(&["remote", "get-url", "origin"]);
        let other = format!("{bare}-other");
        let seen = Push::of_branch(&repo.work, false).expect("reads");
        for set in [
            &["config", "--add", "remote.origin.pushurl", &other][..],
            &["config", &format!("url.{other}.pushInsteadOf"), &bare],
        ] {
            run(set);
            assert!(seen.run(&repo.work).unwrap_err().contains("remote changed"), "{set:?}");
            run(&["config", "--unset", set[set.len() - 2]]);
        }
        // Forced, only over what the card showed.
        run(&["commit", "-q", "--amend", "-m", "other"]);
        let seen = Push::of_branch(&repo.work, true).expect("reads");
        run(&["push", "-q", &bare, "HEAD@{1}:refs/heads/main"]);
        assert!(seen.run(&repo.work).is_err(), "someone else pushed");
        run(&["fetch", "-q", "origin"]);
        Push::of_branch(&repo.work, true).expect("reads").run(&repo.work).expect("pushes");
    }

    #[test]
    fn refuses_what_it_does_not_understand() {
        for line in [
            "git explode",
            "git stage",
            "git discard a --all",
            "git commit",
            "git commit --message  ",
            "git push origin",
            "git push --dry-run",
            "git merge a --mode x",
            "git pull --mode",
            "git pull --mode octopus",
            "git switch a --create --detach",
            "git branch x",
            "git delete-branch x --remote",
            "git reset HEAD",
            "git squash abc",
            "git resolve a.txt",
            "git merge -x",
            "git push-ref +main --remote origin",
        ] {
            assert!(job(line).is_err(), "{line}");
        }
    }
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;
    use serde_json::Value;

    use super::super::test_ui::{self, AppWindow, Repo};
    use super::{Job, Op, PullMode, git_ops};
    use crate::agent_ask::Choice;

    fn open(cx: &mut TestAppContext, name: &str) -> (Repo, AppWindow, usize) {
        let repo = Repo::new(name);
        repo.commit("a.txt", "one\n", "first");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        (repo, app, tab)
    }

    /// Sends a command and answers its card: as told, or with Allow. Reading shows none.
    fn git(
        app: &AppWindow,
        cx: &mut TestAppContext,
        tab: usize,
        words: &[&str],
        answer: Option<(Choice, &dyn Fn())>,
    ) -> Result<Value, String> {
        let reads = matches!(words[0], "status" | "log" | "branches" | "conflicts");
        let args: Vec<&str> = ["git"].iter().chain(words).copied().collect();
        let rx = app.command_later(cx, Some(tab), &args);
        let mut out = None;
        test_ui::wait_until(cx, app.window, |cx| {
            out = rx.try_recv().ok();
            out.is_some() || app.read(cx, |a, _| !a.asks.is_empty())
        });
        if out.is_none() {
            assert!(!reads, "reading asks nothing");
            let (choice, meanwhile) = answer.unwrap_or((Choice::Allow, &|| {}));
            meanwhile();
            let seq = app.read(cx, |a, _| a.asks[0].seq);
            app.act(cx, |a, _, cx| a.answer_ask(seq, choice, cx));
            test_ui::wait_until(cx, app.window, |_| {
                out = rx.try_recv().ok();
                out.is_some()
            });
        } else {
            let refused = out.as_ref().is_some_and(Result::is_err);
            assert!(reads || refused, "{words:?} ran without asking");
        }
        // The next command waits for this one's repository.
        test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.git_busy.is_empty()));
        out.expect("answered")
    }

    fn text(repo: &Repo) -> String {
        std::fs::read_to_string(repo.work.join("a.txt")).expect("the file is there")
    }

    #[gpui_kit::test]
    fn stages_commits_and_records_it(cx: &mut TestAppContext) {
        let (repo, app, tab) = open(cx, "cli-git-commit");
        std::fs::write(repo.work.join("a.txt"), "two\n").expect("writes");
        std::fs::write(repo.work.join("b.txt"), "new\n").expect("writes");
        assert!(git(&app, cx, tab, &["stage", "missing.txt"], None).is_err());
        git(&app, cx, tab, &["stage", "a.txt"], None).expect("stages");
        git(&app, cx, tab, &["commit", "--message", "second change"], None).expect("commits");
        let status = git(&app, cx, tab, &["status"], None).expect("reads");
        assert_eq!(status[0]["changes"].as_array().map(Vec::len), Some(1), "b.txt was not staged");
        let log = git(&app, cx, tab, &["log"], None).expect("reads");
        assert_eq!(log[0]["subject"], "second change");
        assert!(app.read(cx, |a, _| a.alerts.iter().any(|a| a.body.contains("git commit"))));
    }

    #[gpui_kit::test]
    fn what_merges_or_settles_is_refused_on_a_server_before_the_card(cx: &mut TestAppContext) {
        let (_repo, app, tab) = open(cx, "cli-git-server");
        let target = crate::remote::Target::parse("me@server.invalid:/srv/app").expect("a target");
        let root = target.root().expect("a runtime folder");
        for line in [
            "git merge side",
            "git rebase side",
            "git cherry-pick side",
            "git revert HEAD",
            "git stash pop",
            "git pull --mode merge",
            "git pull --mode rebase",
            "git continue",
            "git skip",
            "git abort",
            "git resolve a.txt --with ours",
            "git resolved a.txt",
            "worktree merge side",
        ] {
            let (tx, rx) = smol::channel::unbounded();
            let args = line.split(' ').map(str::to_owned).collect();
            app.act(cx, |a, window, cx| {
                let tab_key = Some(a.workspaces[0].tabs[0].input_key.clone());
                let request = crate::ipc::Request { args, tab: Some(tab), term: None, secret: None, scope: None, tab_key, sender: None };
                // Only while the command starts: the window would ask the server for its files.
                let own = std::mem::replace(&mut a.workspaces[0].root, root.clone());
                let ((), programs) = crate::background::programs_of(|| a.handle_command(request, tx, window, cx));
                a.workspaces[0].root = own;
                assert!(programs.is_empty() && a.asks.is_empty(), "{line}: {programs:?}");
            });
            let answer = rx.try_recv().unwrap_or_else(|_| panic!("{line} is not answered at once"));
            assert_eq!(answer, Err(crate::i18n::tr("remote.unsupported").to_owned()), "{line}");
        }
    }

    #[gpui_kit::test]
    fn discards_only_what_the_user_saw_and_allowed(cx: &mut TestAppContext) {
        let (repo, app, tab) = open(cx, "cli-git-discard");
        let file = repo.work.join("a.txt");
        std::fs::write(&file, "two\n").expect("writes");
        let nothing = || {};
        assert!(git(&app, cx, tab, &["discard", "--all"], Some((Choice::Deny, &nothing))).is_err());
        assert_eq!(text(&repo), "two\n");
        let more = || std::fs::write(repo.work.join("a2.txt"), "late\n").expect("writes");
        let moved = git(&app, cx, tab, &["discard", "--all"], Some((Choice::Allow, &more)));
        assert!(moved.unwrap_err().contains("changed while"));
        assert_eq!(text(&repo), "two\n");
        // The same file in the list, with edits the card was not about.
        let again = || std::fs::write(&file, "three\n").expect("writes");
        for words in [&["discard", "a.txt"][..], &["commit", "--message", "x"], &["reset", "HEAD", "--mode", "hard"]] {
            std::fs::write(&file, "two\n").expect("writes");
            let edited = git(&app, cx, tab, words, Some((Choice::Allow, &again)));
            assert!(edited.unwrap_err().contains("changed while"), "{words:?}");
            assert_eq!(text(&repo), "three\n");
        }
        git(&app, cx, tab, &["discard", "a.txt"], Some((Choice::Allow, &nothing))).expect("discards");
        assert_eq!(text(&repo), "one\n");
    }

    #[test]
    fn a_fetch_goes_only_where_the_card_says() {
        let repo = crate::app::test_ui::Repo::new("cli-git-sources");
        let run = |args: &[&str]| repo.git_ok(args).unwrap_or_else(|| panic!("{args:?}"));
        repo.commit("a.txt", "one\n", "one");
        run(&["push", "-q", "-u", "origin", "main"]);
        run(&["remote", "add", "second", "https://me:secret@example.invalid/x"]);
        let sources = |job: &Job| super::look(&repo.work, job).map(|(_, seen)| seen.sources);
        let names = |job: &Job| sources(job).map(|s| s.into_iter().map(|(name, _)| name).collect::<Vec<_>>());
        assert_eq!(names(&Job::Op(Op::Fetch)), Ok(vec!["origin".into(), "second".into()]));
        // Even when the config says to fetch all of them, a pull contacts the one it follows.
        run(&["config", "fetch.all", "true"]);
        assert_eq!(names(&Job::Pull), Ok(vec!["origin".into()]));
        git_ops::run(&repo.work, &Op::Pull(PullMode::FfOnly)).expect("pulls without the second remote");
        run(&["config", "branch.main.remote", "."]);
        for job in [Job::Pull, Job::Op(Op::Pull(PullMode::Merge))] {
            assert!(sources(&job).is_err_and(|e| e.contains("no remote of this")));
        }
        // Git knows no upstream for an address, so nothing is contacted.
        run(&["config", "branch.main.remote", "https://example.invalid/y"]);
        assert_eq!(names(&Job::Pull), Ok(Vec::new()));
        let pulled = git_ops::run(&repo.work, &Op::Pull(PullMode::Merge)).expect_err("follows nothing");
        assert!(pulled.contains(crate::i18n::tr("graph.reason.no_upstream")), "{pulled}");
        run(&["config", "branch.main.remote", "origin"]);
        run(&["config", "remote.-x.url", "https://example.invalid/z"]);
        assert!(sources(&Job::Op(Op::Fetch)).is_err_and(|e| e.contains("-x")));
    }

    #[gpui_kit::test]
    fn what_a_sync_pulled_asks_again_and_a_remote_delete_is_pinned(cx: &mut TestAppContext) {
        let (repo, app, tab) = open(cx, "cli-git-sync");
        let run = |args: &[&str]| repo.git_ok(args).unwrap_or_else(|| panic!("{args:?}"));
        run(&["push", "-q", "-u", "origin", "main"]);
        run(&["config", "pull.rebase", "false"]);
        let theirs = run(&["commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "theirs"]);
        run(&["push", "-q", "origin", &format!("{theirs}:refs/heads/main")]);
        repo.commit("b.txt", "mine\n", "mine");
        app.front(cx, tab, "claude");
        let rx = app.command_later(cx, Some(tab), &["git", "sync"]);
        let mut first = None;
        for choice in [Choice::Allow, Choice::Deny] {
            let mut seq = None;
            test_ui::wait_until(cx, app.window, |cx| {
                seq = app.read(cx, |a, _| a.asks.iter().map(|a| a.seq).find(|seq| Some(*seq) != first));
                seq.is_some()
            });
            first = seq;
            let seq = seq.expect("a card");
            app.act(cx, |a, _, cx| a.answer_ask(seq, choice, cx));
        }
        let mut out = None;
        test_ui::wait_until(cx, app.window, |_| {
            out = rx.try_recv().ok();
            out.is_some()
        });
        assert!(out.expect("answered").unwrap_err().contains("declined"));
        // Also what runs after the answer, and the second card, is the agent's and not the user's.
        let agent = (serde_json::json!({ "kind": "agent", "agent": "claude" }), serde_json::json!(tab));
        assert_eq!(test_ui::audited("cli.approval"), [agent.clone(), agent.clone()]);
        assert_eq!(test_ui::audited("cli.git"), [agent]);
        assert!(run(&["ls-remote", "origin", "refs/heads/main"]).starts_with(&theirs), "the merge was not pushed");
        // A branch that moved at the remote stays there.
        run(&["push", "-q", "origin", "HEAD~1:refs/tags/v1", "HEAD~1:refs/heads/old"]);
        let full = "refs/heads/old";
        let there = || run(&["ls-remote", "origin", full]);
        // Moved inside the remote: newer Git also updates `origin/old` after a push to the remote's address.
        run(&["-C", &run(&["remote", "get-url", "origin"]), "update-ref", "refs/heads/old", &theirs]);
        let words = ["delete-branch", "old", "--remote", "origin"];
        assert!(git(&app, cx, tab, &words, None).is_err(), "not what was fetched last");
        assert!(!there().is_empty());
        run(&["fetch", "-q", "origin"]);
        git(&app, cx, tab, &words, None).expect("deletes");
        assert!(there().is_empty());
        // Reading the tag opens no local path, so this remote keeps it.
        assert!(git(&app, cx, tab, &["delete-tag", "v1", "--remote", "origin"], None).is_err());
        assert!(!run(&["ls-remote", "origin", "refs/tags/v1"]).is_empty());
        // Files the config hides are listed, and a commit takes only what is listed.
        run(&["config", "status.showUntrackedFiles", "no"]);
        std::fs::write(repo.work.join("key"), "x\n").expect("writes");
        let late = || std::fs::write(repo.work.join("late"), "x\n").expect("writes");
        assert!(git(&app, cx, tab, &["commit", "--message", "m"], Some((Choice::Allow, &late))).is_err());
        assert!(run(&["show", "--format=", "--name-only", "HEAD"]).lines().all(|f| f != "key" && f != "late"));
    }

    #[gpui_kit::test]
    fn the_card_names_the_remote_and_the_branch_that_are_used(cx: &mut TestAppContext) {
        let (repo, app, tab) = open(cx, "cli-git-push");
        let run = |args: &[&str]| repo.git_ok(args).unwrap_or_else(|| panic!("{args:?}"));
        let fork = repo.work.parent().expect("a parent").join("fork.git");
        run(&["init", "-q", "--bare", "-b", "main", &fork.to_string_lossy()]);
        let card = std::cell::RefCell::new(String::new());
        let mut ask = |words: &[&str]| {
            let args: Vec<&str> = ["git"].iter().chain(words).copied().collect();
            let rx = app.command_later(cx, Some(tab), &args);
            test_ui::wait_until(cx, app.window, |cx| !rx.is_empty() || app.read(cx, |a, _| !a.asks.is_empty()));
            let found = app.read(cx, |a, _| a.asks.last().map(|a| (a.seq, format!("{:?}", a.ask))));
            let Some((seq, shown)) = found else { return rx.try_recv().expect("answered") };
            *card.borrow_mut() = shown;
            app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Allow, cx));
            let mut out = None;
            test_ui::wait_until(cx, app.window, |_| {
                out = rx.try_recv().ok();
                out.is_some()
            });
            test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.git_busy.is_empty()));
            out.expect("answered")
        };
        ask(&["push"]).expect("publishes");
        assert!(card.borrow().contains("→ origin/main") && card.borrow().contains("remote.git"), "{}", card.borrow());
        run(&["remote", "add", "fork", &fork.to_string_lossy()]);
        run(&["config", "remote.pushDefault", "fork"]);
        ask(&["push"]).expect("pushes");
        assert!(card.borrow().contains("→ fork/main") && card.borrow().contains("fork.git"), "{}", card.borrow());
        assert_eq!(run(&["ls-remote", "fork", "refs/heads/main"]).split('\t').next(), Some(run(&["rev-parse", "HEAD"]).as_str()));
        // A tag named like the branch does not stand for it.
        run(&["branch", "twin"]);
        let twin = run(&["rev-parse", "refs/heads/twin"]);
        repo.commit("late.txt", "x\n", "second");
        run(&["tag", "twin"]);
        ask(&["rename-branch", "twin", "other"]).expect("renames");
        assert!(card.borrow().contains(&format!("→ {}", &twin[..10])), "{}", card.borrow());
        // The other commit holds a file that only lies around here.
        run(&["rm", "-q", "late.txt"]);
        run(&["commit", "-qm", "third"]);
        std::fs::write(repo.work.join(".git/info/exclude"), "late.txt\n").expect("writes");
        std::fs::write(repo.work.join("late.txt"), "mine\n").expect("writes");
        assert!(ask(&["reset", "HEAD~1", "--mode", "hard"]).unwrap_err().contains("late.txt"));
        assert!(ask(&["resolve", "./a.txt", "--with", "ours"]).unwrap_err().contains("no such file"));
    }

    #[gpui_kit::test]
    fn a_conflict_is_reported_settled_and_continued(cx: &mut TestAppContext) {
        let (repo, app, tab) = open(cx, "cli-git-conflict");
        let first = git(&app, cx, tab, &["branches"], None).expect("reads")[0].as_str().expect("a name").to_owned();
        git(&app, cx, tab, &["switch", "other", "--create"], None).expect("switches");
        repo.commit("a.txt", "theirs\n", "other side");
        git(&app, cx, tab, &["switch", &first], None).expect("switches back");
        repo.commit("a.txt", "ours\n", "our side");
        let out = git(&app, cx, tab, &["merge", "other"], None).expect("stops");
        assert_eq!((&out["done"], &out["conflicts"]["files"][0]["path"]), (&false.into(), &"a.txt".into()));
        let early = git(&app, cx, tab, &["resolved", "a.txt"], None);
        assert!(early.is_err(), "markers are left: {early:?} {}", text(&repo));
        git(&app, cx, tab, &["resolve", "a.txt", "--with", "theirs"], None).expect("takes a side");
        git(&app, cx, tab, &["resolved", "a.txt"], None).expect("marks it");
        git(&app, cx, tab, &["continue"], None).expect("finishes the merge");
        assert_eq!(text(&repo), "theirs\n");
    }
}
