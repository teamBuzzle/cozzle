# CLAUDE.md

cozzle is the ADE for web developers (ADE: Agentic Development Environment), built by the Buzzle team. In one window built with Rust + gpui, the user and Claude Code or Codex share terminals, a browser, Git and files, and the agent uses the same browser the user sees. Keep work pointed at the web development flow: write code, check it in the browser, fix it. It is a public repository (teamBuzzle/cozzle, MIT).

## Never drop or bury a request (mandatory)

Work the user asked for is finished only when it is released and checked there. This rule comes before the other workflow rules.

1. **Write it down at once.** Copy the user's words into the issue or the task list. Three requests in one message are three entries. The same goes for messages that arrive while you work.
2. **Don't change it on your own.** Only the user decides to narrow a request, solve it another way, postpone it or drop it. If there is a reason to, ask right away with `AskUserQuestion`. Until the answer comes, work on what was asked.
3. **Don't shrink the target.** If the user named no screen, platform or document, find every place it applies to. Name what you left out, and why, at once.
4. **Don't pile up finished work.** Push a commit that passes the checks the same day and open the pull request. Merge once CI is green and the repository rules allow it, then release. Work that exists only on a local branch is not "done".
5. **Say the exact state.** Use only: in progress, built but not out, released, checked in the release. List everything in the first two states in every report.
6. **Don't bury questions or drafts in a report.** Ask with `AskUserQuestion`. Put an unanswered question at the top of the next report.
7. **Compare before you finish.** Before you say that everything is done, and after a conversation was summarized, read the user's messages again from the start. Match each one with a pull request or a release. Without evidence it is not done.

Find unmerged work with the commands below. Decide for each branch: ship it, already in main, or drop it. Ask the user before you drop one.

```bash
git fetch -q origin
git worktree list
git branch --no-merged origin/main --sort=-committerdate --format='%(committerdate:short) %(refname:short) %(subject)'
gh pr list --state open --author @me
gh release list --limit 1
```

## Before you start

Follow the rules in `.claude/rules/` every time. A change that breaks them is not done.

| Rule | When |
|---|---|
| `.claude/rules/naming.md` | Every time you write comments, commit messages, docs or UI text |
| `.claude/rules/language.md` | Every time you write comments, commit messages, docs, release notes or issue/PR text |
| `.claude/rules/secure-coding.md` | When you handle files, processes, network, repository settings or secrets |
| `.claude/rules/testing.md` | When you check, test or run the app |
| `.claude/rules/i18n-docs.md` | When UI text, feature behavior, the wiki or the landing docs change |
| `.claude/rules/docs-writing.md` | When you write or edit the landing docs, the wiki or the README |
| `.claude/rules/git-release.md` | When you commit, push or release |
| `.claude/rules/code-quality.md` | When you write or review code |
| `.claude/rules/status-dots.md` | When you add or change UI that shows a state |
| `.claude/rules/agent-cli.md` | When you add or change a setting, action, menu entry or command |

For branch, commit, pull request and review work, use the skills `.claude/skills/{new,commit-push,pr,pr-review,pr-review-apply}/SKILL.md` instead of running `git` and `gh` by hand.

Text injected into agents (`src/agent_guide.md`) follows `.claude/skills/agent-prompt/SKILL.md`, and the wiki (`docs/wiki`) follows `.claude/skills/cozzle-wiki/SKILL.md`.

## Commands

```sh
cargo build --release          # app (cozzle) and CLI (cozzle-cli)
cargo test --release           # unit tests + tests/pty_host.rs
cargo nextest run --release [name]  # the same tests, faster (one process each, as CI runs them); a name part runs only matching tests
scripts/bundle-dev.sh [release] # macOS development cozzle.app (for checking signing, icon, notifications)
sh -n scripts/install.sh       # syntax check of the install script
gh workflow run release.yml -R teamBuzzle/cozzle   # release (the workflow does version, tag, build and publish)
```

## Code navigation MCP

`.mcp.json` registers two servers. They start along with Claude Code when you launch it at the repository root.

- `rust-analyzer`: definitions, references, type info (hover), symbols, diagnostics (`cargo check`) and rename. Use it for work that needs exact positions. Lines and columns count from 0.
- `codemap-search`: finding code when you do not know what it does (BM25 search, results with call relations), plus `read`, `grep` and `find`. Call `initial_instructions` once first. The index is created in `.codemap/` and is not committed.

Install (once):

```sh
rustup component add rust-analyzer
cargo install --locked rust-analyzer-mcp@0.4.0 codemap-search@1.1.0
cargo install --locked cargo-nextest
```

## Structure

- `src/main.rs` startup, `src/app.rs` the whole window (left workspaces and tabs, center tab strip, right panel, status bar). Split large UI pieces into `src/*_view.rs`.
- Terminal: the Ghostty engine from gpui-cn. By default `cozzle-cli pty-host` holds the terminals so they survive an app restart (`src/pty_*.rs`).
- Agents: `src/sessions.rs` (finding session records), `src/subagents.rs`, `src/agent_state.rs`, `src/ai_edits.rs`, `src/usage.rs` (usage received through statusLine).
- Git: `src/workspace.rs` (status, safe git calls), `src/git_ops.rs` (graph actions), `src/graph*.rs`, `src/avatar.rs`.
- Browser: `src/browser*.rs` (WKWebView), saved logins `src/logins*.rs`.
- Settings: `src/settings.rs` (user file + project `.cozzle/settings.json`, which accepts only an allowlist).
- Updates: `src/update.rs`, `src/update/install.rs`. CLI: `src/bin/cozzle-cli.rs`, app control commands `src/commands.rs` and `src/ipc.rs`.
- UI text: `src/i18n.rs` + `locales/*.json` (8 languages).

## Code

- Write comments in English, short, explaining only why. Existing Korean comments need not be rewritten wholesale; translate a Korean comment when you touch that code.
- Look for existing helpers and patterns first and use them. Do not add features or abstractions nobody asked for.
- Leave one unit test that fails when a change with logic breaks.
- When you change user-visible behavior, update the wiki (EN and KO) in the same commit. Do not edit `docs/wiki/log.md`; it is generated (`.claude/rules/i18n-docs.md`).
