---
name: commit-push
description: Run the pre-commit checks, commit with a Conventional Commit message, push the branch. Blocks commits to main by creating a branch first with the new skill. Use when the user says "commit", "push", "commit and push", "커밋", "푸시", "커밋푸시", "올려줘".
---

# Commit and push

Commit current changes, push the branch. Open the pull request afterwards with the `pr` skill.

## Steps

1. **Check the branch.**
   ```sh
   git rev-parse --abbrev-ref HEAD
   gh pr view --json state,url --jq '.state' 2>/dev/null
   ```
   - On `main`, or the branch's PR is `MERGED`: run the `new` skill first. PR still `OPEN`: extra commits and pushes to the same branch are fine.
   - Inside a subagent worktree: commit only. Do not push and do not open a PR; the main session cherry-picks the commits onto a branch, pushes and opens the PR (`.claude/rules/git-release.md`).
<<<<<<< HEAD
2. **Look at the state.** Run `git status`, `git diff`, `git diff --cached` and `git log --oneline -10`. With no changes, say so and stop.
3. **Run the checks** (details in `.claude/rules/testing.md`) after staging the change (step 4) or committing it. Any error blocks the push, including errors that were there before your change.
=======
2. **Look at the state.** `git status`, `git diff`, `git diff --cached`, `git log --oneline -10`. No changes: say so and stop.
3. **Run the checks** (`.claude/rules/testing.md`), in parallel where possible. Any error blocks the commit, including errors from before your change.
>>>>>>> origin/main
   ```sh
   scripts/check-push.sh     # Clippy for macOS, Windows and Linux, the tests, workflow lint; skips itself for docs
   cargo build --release
   scripts/clean-dev.sh      # list only; it must show no leftover process of yours
   ```
<<<<<<< HEAD
   - check-push.sh records the tree it passed, and the `pre-push` hook refuses any other (`git config core.hooksPath .githooks` installs it). Merging main changes the tree, so run it again after a merge or rebase.
   - After 3 failed attempts, stop and tell the user.
4. **Check the content rules** on what will be committed.
=======
   - Docs-only changes can skip the cargo checks; say so.
   - Fix failures, rerun only the failed check. After 3 failed attempts, stop and tell the user.
4. **Check the content rules.**
>>>>>>> origin/main
   - Stage specific files with `git add <file>...`. Never use `git add -A` or `git add .`. Never stage `.env`, keys or tokens; warn instead.
   - Read `git diff --cached` for new brand names of other products (`.claude/rules/naming.md`) and text that is not English (`.claude/rules/language.md`).
   - User-visible behavior changed: same commit updates wiki (`docs/wiki` EN and `*-ko.md`), `docs/wiki/log.md`, 8 `locales/*.json`, 8 `README*.md`, and `src/agent_guide.md` for agent-facing features (`.claude/rules/i18n-docs.md`). Add what is missing before committing.
   - Wiki change alters what users read: update the mapped landing pages (`docs/landing-map.md`) in Korean and English in the same task, note it in `docs/wiki/log.md`.
5. **Write the message.**
   ```
   <type>(<scope>): <description>

   <optional body: why, not what>
   ```
   - Types: `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`, `revert`. The release workflow bumps the version from the type, so match the effect on users: `feat` new capability, `fix` bug, `chore`/`docs`/`refactor` no release-worthy change.
   - English, imperative, lowercase after the prefix, subject under 100 characters. Scope is the area (`browser`, `terminal`, `files`, `agents`).
   - No `Co-Authored-By` line. No issue numbers.
<<<<<<< HEAD
6. **Commit.** Use a HEREDOC for the message. If a hook fails, fix the cause and make a new commit. Never use `--no-verify`, `core.hooksPath` overrides or environment switches to skip hooks, and do not `--amend` a pushed commit.
7. **Push** with `git pull --rebase origin main` first if the branch conflicts with main (then run step 3 again), then `git push -u origin <branch>`.
8. **Report** the branch, short hash, message and push result.
=======
6. **Commit.** HEREDOC for the message. If a hook fails, fix the cause and make a new commit. Never use `--no-verify`, `core.hooksPath` overrides or environment switches to skip hooks, and do not `--amend` a pushed commit.
7. **Push.** If the branch is behind, `git pull --rebase origin main` first. Then `git push -u origin <branch>`.
8. **Report** branch, short hash, message, push result.
>>>>>>> origin/main

## Rules

- Never commit or push to `main`.
- Never push extra commits to a branch whose PR is merged.
- Commit and push do not merge anything. Merging happens through the pull request.
