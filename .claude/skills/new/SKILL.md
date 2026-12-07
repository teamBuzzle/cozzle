---
name: new
description: Create a new git branch from the latest origin/main with a name generated from the task or the pending changes. Use when the user says "new", "new branch", "start new work", "새 브랜치", "새 작업", "브랜치 만들어", or when a commit is requested while on main.
---

# New branch

Create a local branch from the latest `origin/main`. cozzle changes reach main only through a pull request, so every piece of work starts on its own branch.

## Steps

1. Check for pending changes with `git status`, `git diff` and `git diff --cached`.
   - Changes exist: work out the task from them and name the branch without asking.
   - No changes: ask the user what the work is.
2. Generate the name `<type>/<short-kebab-description>`.
   - `type` is a Conventional Commit type: `feat`, `fix`, `refactor`, `perf`, `style`, `test`, `docs`, `build`, `ci`, `chore`, `revert`.
   - The description is English, lowercase, 2-4 words, and says what the branch does, not how (`fix/browser-tab-focus`, `feat/files-quick-open`).
   - If the name exists already, append `-2`, `-3`, and so on.
3. Create it from the remote main. Uncommitted changes carry over.
   ```sh
   git fetch origin main
   git checkout -b <type>/<description> origin/main
   ```
4. Report the branch name and the base commit (`origin/main @ <short sha>`). Do not push.

## Rules

- Never commit to main. When a commit or push is requested on main, or on a branch whose PR is already merged, run this skill first.
- No issue is needed. cozzle has no mandatory issue, so the branch name carries no issue number.
- Subagent worktrees (`.claude/worktrees/<name>`) already have their own branch. Do not create another one there; commit on that branch.
- Keep the name free of other product names (`.claude/rules/naming.md`).
