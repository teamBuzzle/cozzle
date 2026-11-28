---
type: Guide
title: "Right panel"
description: "The Files, Source Control, Search, Agent and Notifications sections of the right panel."
tags: [files, git, search, agent, notifications]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T07:30:00Z" }
sources:
  - id: app
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/app.rs
    title: "src/app.rs"
  - id: workspace
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/workspace.rs
    title: "src/workspace.rs"
  - id: agent-config
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_config.rs
    title: "src/agent_config.rs"
  - id: sessions
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/sessions.rs
    title: "src/sessions.rs"
  - id: notify
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/notify.rs
    title: "src/notify.rs"
---

English | [한국어](Side-Panels-ko.md)

# Right panel

The right panel works on the current workspace. Choose a section with the icon tabs at the top. Hover over an icon to see its name in a tooltip.[^app] Press `⌥⌘B` to hide or show the panel.

| Section | Shortcut | Contents |
|---|---|---|
| Files (파일) | `⇧⌘E` | Folder tree with Git status |
| Source Control (소스 제어) | `⇧⌘G` | Commit and push, changed files |
| Search (검색) | `⇧⌘F` | Text search in the workspace |
| Agent (에이전트) | `⇧⌘S` | Claude Code and Codex configuration and session history |
| Notifications (bell button, 알림) | `⇧⌘N` | Notification list |
| Settings (gear button, 설정) | `⌘,` | See [Settings](Settings.md) |

## Files

- Click a folder to expand or collapse it. Click a file to open it in an [editor tab](File-Editor.md).
- Hidden files (names that start with a dot) and files and folders that Git ignores (`.gitignore` and similar) are dimmed. Items inside an ignored folder are dimmed too.[^workspace]
- Changed files have a colored name and a status letter at the right edge. A folder that contains changes shows a dot.

| Color | Letter | Meaning |
|---|---|---|
| Yellow | `M`, `D` | Modified, deleted |
| Green | `U`, `A` | New (untracked), added or renamed |
| Red | `C` | Conflict |

- Cozzle reads the Git status when you expand a folder, and every 3 seconds while the file list is visible. Outside a Git repository there are no colors.
- The tree shows at most 2,000 rows at a time, so expanding a large `node_modules` does not freeze the screen.
- Context menu
  - Folder: **Open terminal here** (여기서 터미널 열기)
  - File: **Open with default app** (기본 앱으로 열기)
  - Both: **Copy path** (경로 복사), **Copy relative path** (상대 경로 복사), **Show in Finder** (Finder에서 보기)

## Source Control

1. Type a commit message in the message box.
2. Click **Commit** (커밋) or press `⌘↩`, or press Enter in the box. Cozzle **stages all changes** (`git add --all`) and then commits. Commit hooks run as usual.
3. Click **Push** (올리기) or press `⌥⌘P` to run `git push`.

The result appears in a line below the buttons and in [Notifications](#notifications). The **Changes** (변경 사항) list is the output of `git status`. Each file is marked as added, deleted, renamed, new or modified. Right-click a file to open it with the default app or copy its path.

You cannot pick files to commit. To commit only some changes, choose them with `git add` in a terminal and run `git commit`.

## Search

Type in the search box and press Enter. Cozzle searches with `git grep`.

- The search ignores case and matches the text literally (not a regular expression).
- It covers files that Git tracks and new files that are not ignored. Binary files are skipped.
- It shows up to 500 matching lines.
- Right-click a result for **Open with default app**, **Copy file:line** (파일:줄 복사), **Copy line** (줄 내용 복사) and **Copy path**.

Agents run the same search with `cozzle search <query>`.

## Agent

The Agent section has two tabs: **Configuration** (구성) and **Sessions** (세션).

### Configuration

This tab lists the Claude Code and Codex configuration that applies to the workspace, grouped by kind in collapsible groups.[^agent-config]

| Kind | Examples |
|---|---|
| Instructions | The `CLAUDE.md` and `AGENTS.md` chain (workspace, parent folders, user) |
| Settings | A summary such as the number of allowed, ask and denied permissions, the default mode, the number of hooks, the model |
| Skills, commands, prompts, agents, rules | Name and the first line of the description |
| MCP servers, plugins | Name |

- Each item shows its scope: project, parent folder or user.
- Click an item to open it in an editor tab. Right-click for Open, Copy path and Show in Finder.
- Secret values, such as `env` values in settings and the `env` and `headers` of MCP servers, are never shown.
- The tab reloads when you open it and every 3 seconds while you view it.

Agents read the same list with `cozzle agent config`.

### Sessions

This tab lists up to 50 recent Claude Code and Codex sessions that ran in the open workspace folders, newest first.[^sessions] Each row shows the title, tool, workspace, branch and message count.

To continue an earlier session, right-click its row and click **Resume this session** (이 세션 이어서 열기). Cozzle opens a terminal tab in the session's folder and runs `claude --resume <id>` or `codex resume <id>`. The same menu has **Copy title** (제목 복사) and **Copy session ID** (세션 번호 복사).

Cozzle reads:
- Claude Code: `~/.claude/projects/<folder path>/<session>.jsonl`
- Codex: `rollout-*.jsonl` under `~/.codex/sessions/`

## Notifications

Cozzle collects notifications in the app and also shows them as operating system notifications.[^notify]

Cozzle creates a notification when:
- a terminal program sends one (terminal notification escape sequence),
- a terminal exits abnormally,
- a commit or push finishes, or a file fails to open or save,
- an agent runs `cozzle notify "title" "body"`.

Operating system notifications:
- Every notification also appears as an operating system notification, even when you are viewing its tab.
- To turn them off, go to [Settings](Settings.md) → Agent → **System notifications** (시스템 알림). They are on by default. Click **Test notification** (알림 테스트) next to it to check that operating system notifications appear.
- When Cozzle runs as a macOS app bundle, it uses Notification Center, and clicking a notification takes you to its tab. Cozzle asks for notification permission the first time it starts.
- When Cozzle is not a bundle, or Notification Center refuses (for example, for an unsigned build), macOS uses `osascript`. Linux uses `notify-send` and Windows uses a PowerShell toast.

Notifications that arrive while you are not viewing this section add to the unread count on the bell button. Cozzle keeps the latest 100. Click **Clear all** (모두 지우기) or press `⌥⌘K` to empty the list. Right-click a notification for **Copy text** (내용 복사) and **Delete this notification** (이 알림 지우기).

[^app]: [src/app.rs](../../src/app.rs)
[^workspace]: [src/workspace.rs](../../src/workspace.rs)
[^agent-config]: [src/agent_config.rs](../../src/agent_config.rs)
[^sessions]: [src/sessions.rs](../../src/sessions.rs)
[^notify]: [src/notify.rs](../../src/notify.rs)
