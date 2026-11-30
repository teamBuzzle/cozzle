# Git and release rules

- This repository merges and pushes straight to main without PRs. Before pushing, fetch the remote with `git pull --rebase`.
- Commit messages use the Conventional Commits format with an English description (`feat(files): ...`, `fix(terminal): ...`). Do not add a `Co-Authored-By` line.
- Do not bypass hooks (`--no-verify`, `core.hooksPath` and turning them off with environment variables are all forbidden).
- Subagents only commit in their worktree; merging (cherry-pick) and pushing happen in one place. After merging, run the build and tests again.
- Delete a subagent worktree right after it is merged into main (check with `scripts/clean-dev.sh`, then `--yes`). Do not delete a worktree that has changed files or is in use.
- Release with `gh workflow run release.yml -R teamBuzzle/cozzle`. The workflow bumps the version from the commit types and does the tag, build (macOS, Linux, Windows) and publish. Run it after checking that the remote main is up to date, and watch it until it finishes.
- The Linear issue rules do not apply to this repository.
