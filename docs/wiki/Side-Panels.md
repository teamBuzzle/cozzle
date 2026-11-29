---
type: Guide
title: "Right panel"
description: "The Files, Source Control, Search, Agent and Notifications sections of the right panel."
tags: [files, git, search, agent, notifications]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T07:30:00Z" }
sources:
  - id: scm
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/scm_view.rs
    title: "src/scm_view.rs"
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
  - id: ai-edits
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/ai_edits.rs
    title: "src/ai_edits.rs"
  - id: notify
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/notify.rs
    title: "src/notify.rs"
  - id: file-ops
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/file_ops.rs
    title: "src/file_ops.rs"
---

English | [한국어](Side-Panels-ko.md)

# Right panel

The right panel works on the current workspace. Choose a section with the icon tabs at the top. Hover over an icon to see its name in a tooltip.[^app] Press `⌥⌘B` to hide or show the panel.

| Section | Shortcut | Contents |
|---|---|---|
| Files (파일) | `⇧⌘E` | Folder tree with Git status |
| Source Control (소스 제어) | `⇧⌘G` | Commit, sync, stage and discard per repository |
| Search (검색) | `⇧⌘F` | Text search in the workspace |
| Agent (에이전트) | `⇧⌘S` | Claude Code and Codex configuration and session history |
| Notifications (bell button, 알림) | `⇧⌘N` | Notification list |
| Settings (gear button, 설정) | `⌘,` | See [Settings](Settings.md) |

## Files

- Click a folder to expand or collapse it. Click a file to open it in an [editor tab](File-Editor.md).
- Hidden files (names that start with a dot) and files and folders that Git ignores (`.gitignore` and similar) are dimmed. Items inside an ignored folder are dimmed too.[^workspace]
- Changed files have a colored name and a status letter at the right edge, as is conventional in code editors. Hover over a letter to see what it means.
- A folder that contains changes shows the letter of its most important change (C, then M or D, then U or A) in that color. Hover over the letter to see "Contains changes".

| Letter | Color | Meaning |
|---|---|---|
| `M` | Yellow | Modified |
| `A` | Green | Added to the index |
| `U` | Green | Untracked (new file) |
| `R` | Green | Renamed |
| `D` | Red | Deleted |
| `C` | Red | Merge conflict |
| `I` | Dimmed | Ignored by Git. Only the row where the ignore starts shows `I`; items inside are dimmed. |

- cozzle reads the Git status when you expand a folder, and every 3 seconds while the file list is visible. Outside a Git repository there are no colors.
- The tree shows at most 2,000 rows at a time, so expanding a large `node_modules` does not freeze the screen.
### Context menu

Right-click a file or folder to change it without a terminal.[^app] On a file, **New File…**, **New Folder…**, **Open Terminal Here** and **Paste** work in the folder that holds the file.

| Item | What it does |
|---|---|
| **New File…** (새 파일…), **New Folder…** (새 폴더…) | Shows a name field in the tree. Press `Enter` to create, `Escape` to cancel. A new file opens in an editor tab. |
| **Open** (열기) | Files only. Opens the file in an editor tab that stays open. |
| **Open to the Side** (옆 칸에 열기) | Files only, while the workspace is in [split view](Workspaces-and-Tabs.md#split-view). Opens the file in the other pane. |
| **Open in Default App** (기본 앱으로 열기) | Files only. |
| **Open Terminal Here** (여기서 터미널 열기) | Opens a terminal tab in that folder. |
| **Cut** (잘라내기), **Copy** (복사), **Paste** (붙여넣기) | Moves or copies the item into another folder. **Paste** shows only after **Cut** or **Copy**. A cut item is pasted once. |
| **Duplicate** (복제) | Copies the item next to itself. |
| **Copy Path** (경로 복사), **Copy Relative Path** (상대 경로 복사), **Show in Finder** (Finder에서 보기) | On Linux and Windows the last item opens the system file manager. |
| **Rename…** (이름 바꾸기…) | Turns the name into a field. Press `Enter` to rename, `Escape` to cancel. |
| **Delete** (삭제) | Asks first, then moves the item to the Trash. On Linux it uses `gio trash`. |

- When a name is taken, a pasted or duplicated item gets ` copy`, ` copy 2` and so on before the extension, for example `main copy.rs`.[^file-ops]
- A name cannot be empty, `.` or `..`, and cannot contain `/` or `\`.
- cozzle changes only items inside the workspace folder. It also refuses folders that are links to somewhere outside.
- After a rename or move, editor tabs of those files follow the new path. After a delete, their editor tabs close. A tab with unsaved changes stays open, and saving it creates the file again.
- Errors appear in [Notifications](#notifications).

### AI Editing

Below the tree, **AI Editing** (AI 편집 중) lists the files that Claude Code or Codex in this workspace's terminal tabs edited in the last 5 seconds.[^ai-edits]

- The newest edit is at the top. A row leaves 5 seconds after the file's last edit. Another edit to the same file moves it back to the top and restarts the 5 seconds.
- Each row shows the file name, its folder in the workspace, and the agent (**Claude** or **Codex**) in the agent's color.
- Click a row to open the file in a preview tab. A deleted file is struck through.
- Click the header to collapse the list. The section is hidden when the list is empty.
- Drag the line above the list to change its height. Double-click the line to fit the rows again. cozzle keeps the height after a restart.
- Only files inside the workspace folder appear.

cozzle reads the agent's session record, so your own edits usually do not appear:
- Claude Code: the `Edit`, `MultiEdit`, `Write` and `NotebookEdit` tools, including those of subagents.
- Codex: file changes from `apply_patch`. When several Codex sessions run in one folder, each tab follows the session record that its own process has open.
- Shell commands (Claude Code `Bash`, Codex `exec_command`): files in the workspace whose modification time changed while the command ran. A file you save yourself during that time can appear too. `.git`, `node_modules`, `target`, `.next`, `dist` and `build` are skipped.

## Source Control

Source Control shows one block per Git repository in the workspace. Blocks with changes come first. With several repositories, click a block header to fold or unfold it.[^scm]

To commit:

1. Type a message in the message box. The box grows to eight lines. Enter starts a new line.
2. Press `⌘↩` or click **Commit** (커밋). If nothing is staged, cozzle stages all changes (`git add --all`) first. Commit hooks run as usual.

The arrow next to **Commit** opens more ways to commit:

| Item | What it does |
|---|---|
| Commit | Commit only |
| Commit & Push (커밋하고 올리기) | Commit, then push |
| Commit & Sync (커밋하고 동기화) | Commit, then pull and push |
| Amend Last Commit (마지막 커밋 고쳐 쓰기) | Asks first, then replaces the last commit with the staged changes. An empty message keeps the old message. |

The toolbar under the header has:

- The branch button. Click it to switch to another local branch or pick **New Branch…** (새 브랜치…), type a name and press Enter.
- **Sync** (동기화) with the number of commits to pull (`↓`) and push (`↑`). It pulls and then pushes. A branch without an upstream is published to `origin` (or the first remote).
- **Fetch** (가져오기), **Pull** (당기기) and **Push** (올리기, `⌥⌘P`). Pull uses the repository's `pull.rebase` and `pull.ff` settings.
- **⋯** with **Stash** (치워 두기) and **Pop** (꺼내기).

Files are grouped as **Merge Changes** (병합 충돌), **Staged Changes** (커밋할 변경) and **Changes** (변경). Click a group header to fold it. Point at a header for **Stage All**, **Unstage All** and **Discard All Changes**.

Each file row shows the file name, its folder and a status letter (`M` `A` `U` `R` `D` `C`, the same as the file list). A file with staged and unstaged edits appears in both groups.

- Click a row to show its changes below it. Click again to hide them. Long changes stop after 2000 lines.
- Point at a row for **Open File**, **Discard Changes**, **Stage** or **Unstage**.
- Right-click a row for the same items, **Open Changes**, **Add to .gitignore** (new files only), copy path and reveal.

Discard asks first and cannot be undone. Tracked files go back to their staged content, and new files go to the Trash.

The list refreshes every few seconds and right after each action. Errors appear below the commit button and in [Notifications](#notifications). When the workspace has no repository, **Initialize Repository** (저장소 만들기) runs `git init` in the workspace folder.

## Search

Type in the search box and press Enter. cozzle searches with `git grep`.

- The search ignores case and matches the text literally (not a regular expression).
- It covers files that Git tracks and new files that are not ignored. Binary files are skipped.
- It shows up to 500 matching lines.
- Right-click a result for **Open with default app**, **Copy file:line** (파일:줄 복사), **Copy line** (줄 내용 복사) and **Copy path**.

Agents run the same search with `cozzle search <query>`.

## Agent

The Agent section has two tabs: **Configuration** (구성) and **Sessions** (세션).

### Configuration

This tab shows what Claude Code or Codex loads in the workspace.[^agent-config]

1. Pick **Claude Code** or **Codex** at the top.
2. Click a group to expand it. Groups start collapsed, and empty groups are hidden.
3. Click an item to open its file in an editor tab. Markdown files open in the view mode, with the frontmatter as a table.

| Group | What it lists |
|---|---|
| Rules (규칙) | `CLAUDE.md` or `AGENTS.md` files, and files in `rules/` |
| Skills (스킬) | Skills |
| Subagents (서브에이전트) | Claude Code subagents |
| Commands (명령) | Slash commands, Codex prompts and workflows |
| MCP | MCP servers |
| Hooks (훅) | One row per hook event, with its matcher |

- Each row shows the name, a scope tag (**프로젝트** project, **사용자** user, **플러그인** plugin, or **상위 폴더** parent folder) and a one-line description when there is one.
- Items from enabled Claude Code plugins appear as `<plugin>:<name>`.
- When a skill, subagent, command or MCP server has the same name at two levels, only the one that wins is shown, tagged **덮어씀** (overrides). Click the tag to show the hidden one. For Claude Code skills the user one wins; otherwise the project one wins.
- Right-click an item for Open, Copy path and Show in Finder.
- Secret values, such as `env` values in settings, hook commands, and the `env` and `headers` of MCP servers, are never shown.
- The tab reloads when you open it and every 3 seconds while you view it.

Agents read the full list, including settings summaries and plugins, with `cozzle agent config`. Its output does not change with this tab.

### Sessions

This tab lists up to 50 recent Claude Code and Codex sessions that ran in the open workspace folders, newest first.[^sessions] Each row shows the title, tool, workspace, branch and message count.

To continue an earlier session, right-click its row and click **Resume this session** (이 세션 이어서 열기). cozzle opens a terminal tab in the session's folder and runs `claude --resume <id>` or `codex resume <id>`. The same menu has **Copy title** (제목 복사) and **Copy session ID** (세션 번호 복사).

cozzle reads:
- Claude Code: `~/.claude/projects/<folder path>/<session>.jsonl`
- Codex: `rollout-*.jsonl` under `~/.codex/sessions/`

## Notifications

cozzle collects notifications in the app and also shows them as operating system notifications.[^notify]

cozzle creates a notification when:
- a terminal program sends one (terminal notification escape sequence),
- a terminal exits abnormally,
- a commit or push finishes, or a file fails to open or save,
- an agent runs `cozzle notify "title" "body"`.

Operating system notifications:
- Every notification also appears as an operating system notification, even when you are viewing its tab.
- To turn them off, go to [Settings](Settings.md) → Agent → **System notifications** (시스템 알림). They are on by default. Click **Test notification** (알림 테스트) next to it to check that operating system notifications appear.
- When cozzle runs as a macOS app bundle, it uses Notification Center. If Notification Center refuses the signature (for example, for an ad-hoc signed build), cozzle uses the older notification center. cozzle asks for notification permission the first time it starts.
- When cozzle runs as a plain executable on macOS (not an app bundle), it shows no operating system notification. The notification stays in the list.
- Linux uses `notify-send` and Windows uses a PowerShell toast. Clicking these does not move you inside cozzle.

### Clicking a notification

Click a notification in the list, or in macOS Notification Center, to go to the screen it came from. cozzle switches to its workspace, selects the tab (and shows its pane when the view is split), focuses it and marks the notification as read.

| Notification | Click goes to |
|---|---|
| A terminal program, an agent waiting for input, `cozzle notify` from a terminal tab | That tab |
| A file changed on disk, a file failed to open or save | The editor tab of that file, or the file list of its workspace |
| A commit or push result | The Git graph tab of that repository, or Source Control |
| A Git graph action | That Git graph tab |
| A terminal that exited abnormally, a file action that failed | That workspace |
| Project settings that cozzle ignored or could not save | Settings |
| A new version, an update that failed | The update card |

- A row you can click shows a pointer and a hover color. Other rows, such as **Test notification**, have neither.
- If the tab or workspace is closed, the row shows **Tab closed** (탭이 닫혔습니다) or **Already closed** (이미 닫혔습니다) and you cannot click it.
- Tab numbers start again each time cozzle starts. An operating system notification left from an earlier run only brings cozzle to the front, unless it points to a file, a repository or a workspace.

Notifications that arrive while you are not viewing this section put an unread dot on the bell button. cozzle keeps the latest 100. Click **Clear all** (모두 지우기) or press `⌥⌘K` to empty the list. Right-click a notification for **Copy text** (내용 복사) and **Delete this notification** (이 알림 지우기).

[^app]: [src/app.rs](../../src/app.rs)
[^workspace]: [src/workspace.rs](../../src/workspace.rs)
[^ai-edits]: [src/ai_edits.rs](../../src/ai_edits.rs)
[^agent-config]: [src/agent_config.rs](../../src/agent_config.rs)
[^sessions]: [src/sessions.rs](../../src/sessions.rs)
[^notify]: [src/notify.rs](../../src/notify.rs)
[^file-ops]: [src/file_ops.rs](../../src/file_ops.rs)
[^scm]: [src/scm_view.rs](../../src/scm_view.rs), [src/scm.rs](../../src/scm.rs)
