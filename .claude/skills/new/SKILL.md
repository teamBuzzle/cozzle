---
name: new
description: Create a git branch from the latest origin/main, named from the task or the pending changes. Use when the user says "new", "new branch", "start new work", "새 브랜치", "새 작업", "브랜치 만들어", or when a commit is requested while on main.
---

# New branch

Changes reach main only through a pull request, so every piece of work starts on its own branch from the latest `origin/main`.

## Steps

1. Check pending changes: `git status`, `git diff`, `git diff --cached`.
   - Changes exist: work out the task from them, name the branch without asking.
   - No changes: ask the user what the work is.
2. Name it `<type>/<short-kebab-description>`.
   - `type`: `feat`, `fix`, `refactor`, `perf`, `style`, `test`, `docs`, `build`, `ci`, `chore`, `revert`.
   - Description: English, lowercase, 2-4 words, what the branch does, not how (`fix/browser-tab-focus`, `feat/files-quick-open`).
   - Name taken: append `-2`, `-3`, and so on.
3. Create it from the remote main. Uncommitted changes carry over.
   ```sh
   git fetch origin main
   git checkout -b <type>/<description> origin/main
   ```
4. Report branch name and base commit (`origin/main @ <short sha>`). Do not push.

## Rules

- Never commit to main. Commit or push requested on main, or on a branch whose PR is already merged: run this skill first.
- No issue needed; no issue number in the branch name.
- Subagent worktrees (`.claude/worktrees/<name>`) already have their own branch. Do not create another one there; commit on that branch.
- No other product names in the branch name (`.claude/rules/naming.md`).
