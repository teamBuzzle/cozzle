---
name: pr
description: Open a GitHub pull request for the current branch with an English Conventional Commit title, one type label, one mode label, self-assignment, all other collaborators as reviewers, and auto-merge. Use when the user says "pr", "open a PR", "pull request", "PR 만들어", "풀리퀘".
---

# Pull request

Every change to main goes through a pull request approved by one other team member. Squash merge: the PR title becomes the commit message on main, and the release workflow bumps the version from its type.

## Steps

1. **Gather facts** (in parallel).
   ```sh
   git rev-parse --abbrev-ref HEAD
   git status
   git log --oneline origin/main..HEAD
   git diff origin/main...HEAD --stat
   gh api user --jq '.login'
   gh api repos/{owner}/{repo}/collaborators --jq '.[].login'
   ```
   - On `main`, or no commits ahead of `origin/main`: stop and say so.
   - Uncommitted changes: warn before continuing.
   - Base is `main`.
2. **Read the whole diff** (`git diff origin/main...HEAD`): what changed, why, how risky.
3. **Title.** English Conventional Commit, under 70 characters (`fix(browser): keep focus after a tab switch`). Pick the type by the effect on users; it decides the version bump.
4. **Labels.** Exactly one `type:` and one `mode:` label.
   - `type: feat`, `fix`, `refactor`, `perf`, `style`, `test`, `docs`, `build`, `ci`, `chore`, `revert`: same word as the title type.
   - `mode: ai` (an agent drove the work), `mode: human`, `mode: mixed` (both contributed a lot). Decide from the conversation and commits; ask the user when unsure.
5. **Body** from `.github/pull_request_template.md`, in English, every section filled in:
   - `## Summary`: what changed and why.
   - `## Impact`: scope, risk (low, medium, high), how to roll back.
   - `## Checks`: results of `cargo build --release`, `cargo test --release` and clippy, what you checked in the app, evidence such as test output or a `shot` image (no sensitive data, see `.claude/rules/testing.md`). Say plainly what you could not check.
   - `## Review Focus`: where to look first.
   - Note the wiki, locale and README updates, or why none were needed. No closing keywords or issue references; there is no mandatory issue.
6. **Push and create.**
   ```sh
   git push -u origin "$(git rev-parse --abbrev-ref HEAD)"
   gh pr create --base main --title "<title>" --body "$(cat <<'EOF'
   <body>
   EOF
   )" --label "type: <type>" --label "mode: <mode>" --assignee "@me" --reviewer "<login>,<login>"
   ```
   Reviewers: all collaborators except yourself, joined by commas. If you are the only collaborator, leave `--reviewer` out and tell the user.
7. **Enable auto-merge**: the PR merges once one teammate approves and CI is green.
   ```sh
   gh pr merge <number> --auto --squash
   ```
   If the repository rejects auto-merge, or the PR is a draft, report that and leave the PR open.
8. **Report** PR URL, labels, reviewers, two-line summary.

## After the PR

- Do not poll for approval or merge: every session shares the API limits. Check once when the user comes back to the task.
- PR merged: delete your worktree and local branch right away. Check with `scripts/clean-dev.sh`, then run it with `--yes`. Do not delete a worktree that has changed files or is in use. Merged more than one change: pull `main`, run `cargo build --release` and `cargo test --release` again.
- Subagents never open PRs. The main session cherry-picks their commits onto a branch and opens the PR with this skill.

## Rules

- Always self-assign and request all other collaborators.
- Never merge without approval. `gh pr merge` is allowed only with `--auto`; never without it, never with `--admin`.
- English title and body; no `Co-Authored-By`; no other product names (`.claude/rules/naming.md`).
- Never skip hooks or force-push `main`.
