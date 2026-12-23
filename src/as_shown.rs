//! What a dialog or menu of the Git graph showed, compared with the repository right before its action
//! runs. The checkout and the stash list can change while a question is open; the action then stops.

use std::path::Path;

use crate::git_ops::Op;
use crate::i18n::{tr, tr_args};
use crate::workspace as ws_git;

/// The checked-out branch and its newest commit, as the user saw them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// None with a detached HEAD.
    pub branch: Option<String>,
    pub head: Option<String>,
    /// The newest commit of the branch a question wants to delete.
    pub tip: Option<String>,
}

impl Shown {
    /// `op`, if it still does what was shown. A stash is named by its commit in the app; Git wants its
    /// place in the list, which is looked up here.
    pub fn settle(&self, root: &Path, op: Op) -> Result<Op, String> {
        Ok(match op {
            Op::Pull(_)
            | Op::Push
            | Op::CherryPick { .. }
            | Op::Revert { .. }
            | Op::Merge(_)
            | Op::Rebase(_)
            | Op::Rewrite { .. } => {
                still_on(root, self.branch.as_deref())?;
                // Without a branch, only the commit says where this is.
                if self.branch.is_none() {
                    unmoved(root, "HEAD", "HEAD", &self.head)?;
                }
                op
            }
            Op::Reset { .. } => {
                still_on(root, self.branch.as_deref())?;
                // A commit made since then would be lost without a word.
                unmoved(root, "HEAD", self.branch.as_deref().unwrap_or("HEAD"), &self.head)?;
                op
            }
            Op::DeleteBranch { ref name, force: true } => {
                unmoved(root, &format!("refs/heads/{name}"), name, &self.tip)?;
                op
            }
            Op::StashApply(id) => Op::StashApply(stash(root, &id)?),
            Op::StashPop(id) => Op::StashPop(stash(root, &id)?),
            Op::StashDrop(id) => Op::StashDrop(stash(root, &id)?),
            Op::StashBranch { name, stash: id } => Op::StashBranch { name, stash: stash(root, &id)? },
            other => other,
        })
    }
}

/// An error that names both branches when `branch` is not the checked-out one any more.
pub fn still_on(root: &Path, branch: Option<&str>) -> Result<(), String> {
    let now = ask(root, &["symbolic-ref", "-q", "HEAD"]);
    // Git shortens the name to `heads/x` when a tag `x` exists.
    let full = branch.map(|b| format!("refs/heads/{}", b.strip_prefix("heads/").unwrap_or(b)));
    if now == full || now.as_deref() == branch.map(|b| format!("refs/heads/{b}")).as_deref() {
        return Ok(());
    }
    let now = now.as_deref().map_or("HEAD", |n| n.strip_prefix("refs/heads/").unwrap_or(n));
    Err(tr_args("graph.error.branch_changed", &[("was", &branch.unwrap_or("HEAD")), ("now", &now)]))
}

/// The commit a branch points to.
pub fn tip(root: &Path, branch: &str) -> Option<String> {
    ask(root, &["rev-parse", "--verify", "-q", &format!("refs/heads/{branch}")])
}

fn unmoved(root: &Path, name: &str, shown_as: &str, was: &Option<String>) -> Result<(), String> {
    if *was == ask(root, &["rev-parse", "--verify", "-q", name]) {
        return Ok(());
    }
    Err(tr_args("graph.error.head_moved", &[("branch", &shown_as)]))
}

/// The present `stash@{n}` of the stash commit `id`.
pub fn stash(root: &Path, id: &str) -> Result<String, String> {
    ask(root, &["stash", "list", "--format=%H"])
        .and_then(|list| list.lines().position(|l| l == id))
        .map(|n| format!("stash@{{{n}}}"))
        .ok_or_else(|| tr("graph.error.gone").to_owned())
}

fn ask(root: &Path, args: &[&str]) -> Option<String> {
    let out = ws_git::quiet_git(root).args(args).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (out.status.success() && !text.is_empty()).then_some(text)
}
