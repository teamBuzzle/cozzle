---
type: Guide
title: "GitHub pull requests and issues"
description: "How the Git panel shows a branch's GitHub pull request with its checks and review comments, how to create, merge and hand a pull request to an agent, and how to start agents from issues with a queue."
tags: [git, github, agents]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-12-03T09:00:00Z" }
sources:
  - id: github
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/github.rs
    title: "src/github.rs"
  - id: view
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/github_view.rs
    title: "src/github_view.rs"
---

English | [한국어](GitHub-ko.md)

# GitHub pull requests and issues

This page is for people who keep their repositories on GitHub. It shows how to follow a branch's pull request in the Git panel, hand failing checks and review comments to an agent, and start agents from issues.

cozzle uses the `gh` command you already installed and signed in to. It has no GitHub login of its own and never reads your token.[^github] If `gh` is missing, the panel says **Install and sign in to gh**.

## Pull request card

Open the Git panel (Source Control). Under each repository's toolbar, a card shows the pull request of the current branch, if the branch's remote is on GitHub:[^view]

- The number, title and state (**Open**, **Draft**, **Merged**, **Closed**). Click the title to open the pull request in a browser tab.
- Checks: passed, failed and pending counts.
- The review decision (**Approved**, **Changes requested**, **Review required**) and the number of unresolved review comments.

With no pull request, the card shows **No pull request** and **Create PR**.

### Actions

| Action | What it does |
|---|---|
| **Create PR** | Opens a form with a title and description from the branch's commits, a **Base** picker and a **Draft** switch. **Create PR** pushes the branch and runs `gh pr create`. |
| **Files** | Lists the files the pull request changes. Click one to open its diff in the panel's diff view; unresolved review comments appear under their lines. You can add your own line comments there and send them, like any diff. |
| **Send Failing Checks to Agent** | Reads the end of each failed job's log (`gh run view --log-failed`, trimmed) and types it, with a short task, into the agent working in that worktree, or else the workspace's focused agent. |
| **Send Review Comments to Agent** | Sends every unresolved review comment with its file and line the same way. |
| **Merge** | Asks again inline: **Merge #n into base?** with the repository's merge method (squash, merge commit or rebase). It merges only if the branch head is still the commit you saw. |

Logs and comments are sent marked as data, with an instruction that the agent should fix and commit but not push, reply on GitHub or merge.

### When it refreshes

GitHub API limits are shared by all of your sessions, so the card asks GitHub as little as it can:

- One request reads the pull request, checks, review threads and merge settings.
- It refreshes when the window comes to the front (at most every 15 seconds), and after a push, any other Git action or a card action (at most every 5 seconds).
- While checks are pending, it checks them at most once a minute, only while the window is in front and the Git panel is open. That request is conditional (`If-None-Match`) and costs nothing when nothing changed.
- Otherwise it never polls.

## Issues

At the end of the Git panel, **Issues** lists the repository's open issues. Choose **Assigned to Me** or **All Open**, and type in the search field and press Enter to filter. Click an issue to open it in a browser tab.

**Start** on an issue:

1. Creates a worktree and branch named `issue-<number>-<title words>` (letters and digits only) next to the repository, like other agent worktrees.
2. Opens a terminal tab there named `#<number>`.
3. Starts your default agent (the **Agent when none is running** setting; Claude Code with **Ask Each Time**) with a prompt made of the issue title, body and link.

Agents started this way count toward the agent limit (4, or less if your organization's `fanOut` policy says so; 0 turns it off). More issues wait in a queue under the list; **Cancel** removes one. Each waiting issue starts when a running one finishes its first turn, exits, or its tab closes.

When an issue agent finishes, the issue appears under **Finished** with **Create PR**. It opens the form in that worktree with `Refs #<number>` in the description, so merging does not close the issue by itself.

## Commands for agents

Agents in cozzle terminals can read the same information without calling `gh` in a loop. See [cozzle CLI](Cozzle-CLI.md#github).

```
cozzle pr status
cozzle pr checks
cozzle pr comments
cozzle issue list [--mine] [--search <text>]
cozzle issue start <number>
cozzle issue queue
```

## Limits

- Only the branch's remote (or `origin`) is used, and only GitHub and GitHub Enterprise URLs are recognized. A pull request from a fork into another repository is not shown.
- The pull request diff compares with the base branch as last fetched (`<remote>/<base>`); fetch first if it looks out of date.
- Review comments show on the lines they point to in the current diff; comments on lines that no longer exist are still sent with **Send Review Comments to Agent**.

[^github]: [src/github.rs](../../src/github.rs)
[^view]: [src/github_view.rs](../../src/github_view.rs)
