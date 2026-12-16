---
type: Guide
title: "Pull requests and issues (GitHub, GitLab, Gitea, Forgejo)"
description: "How the Changes panel shows a branch's pull request or merge request on GitHub, GitLab, Gitea or Forgejo with its checks and review comments, how to create, merge and hand a pull request to an agent, and how to start agents from issues with a queue."
tags: [git, github, gitlab, gitea, agents]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-12-03T09:00:00Z" }
sources:
  - id: github
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/github.rs
    title: "src/github.rs"
  - id: view
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/github_view.rs
    title: "src/github_view.rs"
  - id: forge
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/forge.rs
    title: "src/forge.rs"
  - id: gitlab
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/gitlab.rs
    title: "src/gitlab.rs"
  - id: gitea
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/gitea.rs
    title: "src/gitea.rs"
---

English | [한국어](GitHub-ko.md)

# Pull requests and issues

This page is for people who keep their repositories on GitHub, GitLab, Gitea or Forgejo. It shows how to follow a branch's pull request (merge request on GitLab) in the Changes panel, hand failing checks and review comments to an agent, and start agents from issues.

cozzle uses the command line tool you already installed and signed in to: `gh` for GitHub, `glab` for GitLab, `tea` for Gitea and Forgejo. It has no login of its own and never reads your token.[^github] If the tool is missing or not signed in to that server, the panel says **Install and sign in to gh** (or `glab`, `tea`).

## Which hosts work

cozzle looks at the URL of the branch's remote (or `origin`) and decides the host from its name:[^forge]

| Host | Found by | Pull requests, checks, issues | Review comments | Failed job logs | Links in the Git graph |
|---|---|---|---|---|---|
| GitHub, GitHub Enterprise | `github.com`, a host in `gitHosts` | `gh` | ✓ | ✓ (Actions) | ✓ |
| GitLab (gitlab.com and self-hosted) | `gitlab.com`, a host in `gitHosts` | `glab` | ✓ (unresolved discussions) | ✓ (job log) | ✓ |
| Gitea, Forgejo | `gitea.com`, `codeberg.org`, a host in `gitHosts` | `tea` (a version with `tea api`) | – | – | ✓ |
| Bitbucket Cloud, Bitbucket Data Center | `bitbucket.org`, a host starting with `bitbucket.` | – | – | – | ✓ |
| Any other server (plain git over SSH or HTTPS) | – | – | – | – | – |

Clone, fetch, push, the graph and every other Git feature work with any remote, including SSH on another port (`ssh://git@host:2222/group/repo.git`) and HTTPS with a port.

For a self-hosted server whose name does not say what it runs, add it to `gitHosts` in your settings file (`~/.config/cozzle/settings.json`). The value is `github`, `gitlab`, `bitbucket` (Data Center), `gitea`, `forgejo`, or `none` to treat the host as plain git. A project's `.cozzle/settings.json` cannot set it, because it decides which tool cozzle calls.

```json
{ "gitHosts": { "git.example.com": "gitlab", "code.example.org": "forgejo" } }
```

- **GitLab**: `glab` must be signed in to that host (`glab auth login --hostname git.example.com`). cozzle calls `glab api --hostname <host>` on the GitLab REST API. Nested groups (`group/subgroup/repo`) work.
- **Gitea and Forgejo**: `tea` needs a login whose URL or SSH host is the remote's host (`tea login add`). cozzle reads the login names from `tea logins list` (it lists no tokens) and calls `tea api -l <login>`. **Assigned to Me** uses that login's user name.
- **Bitbucket** has no official command line tool, and cozzle does not keep tokens, so there is no pull request card or issue list for it. The Git graph still opens commits, branches and tags on Bitbucket.

## Pull request card

Open the Changes panel. Under each repository's toolbar, a card shows the pull request of the current branch, if the branch's remote is on one of the hosts above with a tool:[^view]

- The number (`!12` on GitLab), title and state (**Open**, **Draft**, **Merged**, **Closed**). Click the title to open the pull request in a browser tab.
- Checks: passed, failed and pending counts.
- The review decision (**Approved**, **Changes requested**, **Review required**) and the number of unresolved review comments.

With no pull request, the card shows **No pull request** and **Create PR** (**No merge request** and **Create MR** on GitLab).

### Actions

| Action | What it does |
|---|---|
| **Create PR** | Opens a form with a title and description from the branch's commits, a **Base** picker and a **Draft** switch. **Create PR** pushes the branch the form was opened on (it stops if another one is checked out) and opens the pull request with `gh pr create`, or through the GitLab or Gitea API with `glab api` or `tea api`. **Draft** becomes a `Draft:` title on GitLab and a `WIP:` title on Gitea and Forgejo. If the push went to another repository (`remote.pushDefault`, `pushurl`), cozzle opens no pull request and says so. |
| **Files** | Lists the files the pull request changes. Click one to open its diff in the panel's diff view; unresolved review comments appear under their lines. You can add your own line comments there and send them, like any diff. |
| **Send Failing Checks to Agent** | Reads the end of each failed job's log (`gh run view --log-failed` on GitHub, the job log on GitLab, trimmed; on Gitea and Forgejo only the names of the failed checks) and types it, with a short task, into the agent working in that worktree, or else the workspace's focused agent. If that workspace is closed meanwhile, nothing is sent to a workspace without this repository. |
| **Send Review Comments to Agent** | Sends every unresolved review comment with its file and line the same way. |
| **Merge** | Asks again inline: **Merge #n into base?** with the repository's merge method (squash, merge commit or rebase). It merges only if the branch head is still the commit you saw; a new commit closes the question. |

Logs and comments are sent marked as data, with an instruction that the agent should fix and commit but not push, reply on the pull request or merge.

### When it refreshes

API limits are shared by all of your sessions, so the card asks the host as little as it can:

- On GitHub, one request reads the pull request, checks, review threads and merge settings. On GitLab it takes four small requests (project, merge requests of the branch, commit statuses, discussions), on Gitea and Forgejo three (repository, pull requests, commit status).
- It refreshes when the window comes to the front (at most every 15 seconds), and after a push, any other Git action or a card action (at most every 5 seconds).
- While checks are pending, it checks them at most once a minute, only while the window is in front and the Changes panel is open. On GitHub that request is conditional (`If-None-Match`) and costs nothing when nothing changed; on the other hosts it reads the commit statuses again.
- Otherwise it never polls.

## Issues

At the end of the Changes panel, **Issues** lists the repository's open issues. Choose **Assigned to Me** or **All Open**, and type in the search field and press Enter to filter. Click an issue to open it in a browser tab.

**Start** on an issue:

1. Creates a worktree and branch named `issue-<number>-<title words>` (letters and digits only) next to the repository, like other agent worktrees.
2. Opens a terminal tab there named `#<number>`.
3. Starts your default agent (the **Agent when none is running** setting; Claude Code with **Ask Each Time**) with a prompt made of the issue title, body and link.

Agents started this way count toward the agent limit (4, or less if your organization's `fanOut` policy says so; 0 turns it off). More issues wait in a queue under the list; **Cancel** removes one. Each waiting issue starts when a running one finishes its first turn, exits, or its tab closes.

When an issue agent finishes, the issue appears under **Finished** with **Create PR**. It opens the form in that worktree with `Refs #<number>` in the description, so merging does not close the issue by itself.

## Commands for agents

Agents in cozzle terminals can read the same information without calling `gh`, `glab` or `tea` in a loop. See [cozzle CLI](Cozzle-CLI.md#github).

```
cozzle pr status
cozzle pr checks
cozzle pr comments
cozzle issue list [--mine] [--search <text>]
cozzle issue start <number>
cozzle issue queue
```

## Limits

- Only the branch's remote (or `origin`) is used, and only the hosts in [Which hosts work](#which-hosts-work). A pull request from a fork into another repository is not shown.
- A self-hosted GitHub Enterprise, GitLab, Gitea or Forgejo server needs a `gitHosts` entry; cozzle does not guess it from the host name, because the remote comes from the repository and `gh`, `glab` and `tea` may send your token to the host they are given. Before, every unknown host was treated as GitHub Enterprise.
- GitLab checks are the commit statuses of the merge request's head commit. A merged-results pipeline that runs on a different commit does not show there.
- On Gitea and Forgejo, the pull request is found among the 50 most recently updated ones; review comments and the review decision are not read.
- The pull request diff compares with the base branch as last fetched (`<remote>/<base>`); fetch first if it looks out of date.
- Review comments show on the lines they point to in the current diff; comments on lines that no longer exist are still sent with **Send Review Comments to Agent**.

[^github]: [src/github.rs](../../src/github.rs)
[^view]: [src/github_view.rs](../../src/github_view.rs)
[^forge]: [src/forge.rs](../../src/forge.rs), [src/gitlab.rs](../../src/gitlab.rs), [src/gitea.rs](../../src/gitea.rs)
