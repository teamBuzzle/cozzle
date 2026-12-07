# Git and release rules

- Every change reaches main through a pull request. main is protected: a pull request needs one approval from a team member other than its author, a green CI (build, test and Clippy on macOS, Linux and Windows, and cargo-deny), and approval again after new commits. Nobody pushes to main directly; only the release workflow's version commit is exempt.
- Use the skills in `.claude/skills`: `new` (branch from the latest main), `commit-push`, `pr` (labels, template, reviewers, auto-merge with squash), `pr-review`, `pr-review-apply`.
- The pull request title is the squash commit message, so it follows the commit format below; the release workflow bumps the version from it.
- Commit messages use the Conventional Commits format with an English description (`feat(files): ...`, `fix(terminal): ...`). Do not add a `Co-Authored-By` line.
- Do not bypass hooks (`--no-verify`, `core.hooksPath` and turning them off with environment variables are all forbidden).
- Subagents only commit in their worktree; the main session cherry-picks their commits onto one branch, runs the build and tests again, and opens the pull request.
- Agent sessions build into one shared build dir (`CARGO_BUILD_BUILD_DIR` in `.claude/settings.json`), so a worktree keeps only its final binaries. Do not point a worktree at its own `CARGO_TARGET_DIR` or `target-*` copy; that duplicates every dependency build (about 10 GB each).
- Delete a subagent worktree right after it is merged into main (check with `scripts/clean-dev.sh`, then `--yes`). Do not delete a worktree that has changed files or is in use.
- Release with `gh workflow run release.yml -R teamBuzzle/cozzle` after the pull requests for the release are merged. The workflow bumps the version from the commit types and does the tag, build (macOS, Linux, Windows) and publish. Run it after checking that the remote main is up to date, and watch it until it finishes.
- The Linear issue rules do not apply to this repository.
