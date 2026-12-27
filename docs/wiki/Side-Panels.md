---
type: Guide
title: "Right panel"
description: "The Files, Changes, Search, Problems, Agent and Notifications sections of the right panel."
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
  - id: agent-state
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_state.rs
    title: "src/agent_state.rs"
  - id: file-ops
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/file_ops.rs
    title: "src/file_ops.rs"
  - id: search
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/search.rs
    title: "src/search.rs"
  - id: problems
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/problems_view.rs
    title: "src/problems_view.rs"
  - id: checkpoints
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/checkpoints.rs
    title: "src/checkpoints.rs"
---

English | [한국어](Side-Panels-ko.md)

# Right panel

The right panel works on the current workspace. Choose a section with the icons at the top. Hover over an icon to see its name in a tooltip.[^app] Press `⌥⌘B` to hide or show the panel.

The bar at the top has three parts:

1. **Files**, **Changes**, **Search** and **Agent**.
2. **⋯ Editor Tools**, which opens **Problems** and **Debug**. **Problems** also shows on the bar with a red count while there are problems, and **Debug**, with its icon at play, while a debug session runs.
3. Notifications, Settings and the panel button, dimmed at the right.

| Section | Shortcut | Contents |
|---|---|---|
| Files | `⇧⌘E` | Folder tree with Git status |
| Changes | `⇧⌘G` | Commit, sync, stage and discard per repository |
| Search | `⇧⌘F` | Text search in the workspace |
| Problems (**⋯**) | | Problems of open files, by file |
| Debug (**⋯**) | | See [Debugger](File-Editor.md#debugger) |
| Agent | `⇧⌘S` | Configuration and session history of the coding agents you use |
| Notifications (bell button) | `⇧⌘N` | Notification list |
| Settings (gear button) | `⌘,` | See [Settings](Settings.md) |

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

- cozzle reads the Git status when you expand a folder, come back to the window, or change files in the workspace while the file list is visible. It notices changes from any program within a few seconds, commits and checkouts included, and reads once a minute without one. On a network drive, and on Linux in a workspace with more than 10,000 folders that Git does not ignore or when the system's limit on watched folders is reached, it reads every 30 seconds instead. In a very large repository it waits longer between reads. Nothing is read while the panel is closed or the window is hidden; the status is read again as soon as it comes back into view. Windows, and some Linux desktops, count a window as hidden only when it is minimized, not when other windows cover it. Outside a Git repository there are no colors. Uncommitted edits inside a submodule are not marked (a submodule moved to another commit is), because reading them would run that submodule's own Git config.
- The tree shows at most 2,000 rows at a time, so expanding a large `node_modules` does not freeze the screen.
### Context menu

Right-click a file or folder to change it without a terminal.[^app] On a file, **New File…**, **New Folder…**, **Open Terminal Here** and **Paste** work in the folder that holds the file.

| Item | What it does |
|---|---|
| **New File…**, **New Folder…** | Shows a name field in the tree. Press `Enter` to create, `Escape` to cancel. A new file opens in an editor tab. |
| **Open** | Files only. Opens the file in an editor tab that stays open. |
| **Open to the Side** | Files only, while the workspace is in [split view](Workspaces-and-Tabs.md#split-view). Opens the file in the other pane. |
| **Open in Default App** | Files only. |
| **Find in Folder…** | Opens [Search](#search) with **Files to include** set to that folder. |
| **Open Terminal Here** | Opens a terminal tab in that folder. |
| **Cut**, **Copy**, **Paste** | Moves or copies the item into another folder. **Paste** shows only after **Cut** or **Copy**. A cut item is pasted once. |
| **Duplicate** | Copies the item next to itself. |
| **Copy Path**, **Copy Relative Path**, **Show in Finder** | On Linux and Windows the last item opens the system file manager. |
| **Rename…** | Turns the name into a field. Press `Enter` to rename, `Escape` to cancel. |
| **Delete** | Asks first, then moves the item to the Trash. On Linux it uses `gio trash`, and on Windows the Recycle Bin. |

- When a name is taken, a pasted or duplicated item gets ` copy`, ` copy 2` and so on before the extension, for example `main copy.rs`.[^file-ops]
- A name cannot be empty, `.` or `..`, and cannot contain `/` or `\`.
- cozzle changes only items inside the workspace folder. It also refuses folders that are links to somewhere outside.
- After a rename or move, editor tabs of those files follow the new path. After a delete, their editor tabs close. A tab with unsaved changes stays open, and saving it creates the file again.
- Errors appear in [Notifications](#notifications).

### AI Editing

Below the tree, **AI Editing** lists the files that Claude Code or Codex in this workspace's terminal tabs edited in the last 5 seconds.[^ai-edits]

- The newest edit is at the top. A row leaves 5 seconds after the file's last edit. Another edit to the same file moves it back to the top and restarts the 5 seconds.
- Each row shows the file name, its folder in the workspace, and the agent (**Claude** or **Codex**) in the agent's color.
- Click a row to open the file in a preview tab. A deleted file is struck through.
- Click the header to collapse the list. The section is hidden when the list is empty.
- Drag the line above the list to change its height. Double-click the line to fit the rows again. cozzle keeps the height after a restart.
- Only files inside the workspace folder appear.

cozzle reads what the agent reports, so your own edits usually do not appear:
- Claude Code: the `Edit`, `MultiEdit`, `Write` and `NotebookEdit` tools, including those of subagents. cozzle reads them from two places: the `cozzle-cli agent-hook` hook that cozzle adds when it starts Claude Code, and the session record. The hook still works when the session record is not saved, appears late (subagents in their own worktree) or is hard to match to the tab. The same edit from both places shows as one row.
- Codex: file changes from `apply_patch`. When several Codex sessions run in one folder, each tab follows the session record that its own process has open.
- Shell commands (Claude Code `Bash`, Codex `exec_command`): files in the workspace whose modification time changed while the command ran. When a Claude Code command runs in a Git worktree inside the workspace, cozzle looks in that worktree. A file you save yourself during that time can appear too. `.git`, `node_modules`, `target`, `.next`, `dist` and `build` are skipped.

### Checkpoints

At the start of each agent turn, cozzle takes a checkpoint of the workspace files, apart from your Git history.[^checkpoints] **Checkpoints** below the tree lists the turns of the tab you are on, newest first.

- Each row shows the first line of the prompt (or **Agent turn** when cozzle does not know it), how long ago, and how many files changed since.
- **Changes Since** lists those files: `A` created, `D` deleted, `M` changed. Click one to open it.
- **Restore Files to Here** asks **Restore N files?** in the row; click **Restore** to go on. cozzle first takes a **Before restore** checkpoint, so you can undo the restore the same way. Changed and deleted files come back, and files created since go to the Trash. A submodule added since stays, unless the checkpoint has files in its place. Take a submodule that went to the Trash out of there yourself: undoing the restore does not bring it back. A file in the way that no checkpoint can hold, such as one that Git ignores by now or one that grew too large, goes to the Trash too. Files that did not change are left alone.
- Commits and branches are never rewritten. If you committed after the checkpoint, only the files go back and the notification says the commits were kept.
- Claude Code, Gemini CLI, Qwen Code and GitHub Copilot CLI get checkpoints: their [hooks](AI-Agents.md#agent-support-levels) tell cozzle that a turn starts. Codex, OpenCode and the other agents do not.
- Only Git repositories get checkpoints. In other folders the section says so.
- If cozzle cannot take a checkpoint, Notifications says **No checkpoint for this turn** with the reason, once per tab.
- Ignored files and files over 5 MB are left out, and SSH workspaces have none.
- Checkpoints follow the tab through restarts. Those of tabs that are gone (closed, or not restored) are listed under **Earlier sessions**, never under another tab.
- When a turn starts: Claude Code's `UserPromptSubmit` hook, before the agent does anything. For Codex and other agents, when the tab turns to working, up to 2 seconds later.
- cozzle keeps the newest 50 per workspace. Set `checkpointLimit` (1–1000) in `~/.config/cozzle/settings.json` to change it.
- A checkpoint is a commit under `refs/cozzle/checkpoints/<tab key>/<time>`, made with a temporary index. Your index, branches, stash and reflog do not change, and the Git graph does not show these refs. `git log --all` does.
- Agents can list, compare and restore them with [`cozzle checkpoint`](Cozzle-CLI.md); a restore from an agent waits for your **Allow** on the request card.

## Changes

The Changes panel shows one block per Git repository in the workspace. Blocks with changes come first. With several repositories, click a block header to fold or unfold it.[^scm]

To commit:

1. Type a message in the message box. The box grows to eight lines. Enter starts a new line.
2. Press `⌘↩` or click **Commit**. If nothing is staged, cozzle stages all changes (`git add --all`) first. Commit hooks run as usual.

The arrow next to **Commit** opens more ways to commit:

| Item | What it does |
|---|---|
| Commit | Commit only |
| Commit & Push | Commit, then push |
| Commit & Sync | Commit, then pull and push |
| Amend Last Commit | Asks first, then replaces the last commit with the staged changes. An empty message keeps the old message. |

The toolbar under the header has:

- The branch button. Click it to switch to another local branch or pick **New Branch…**, type a name and press Enter.
- **Sync** with the number of commits to pull (`↓`) and push (`↑`). It pulls and then pushes. A branch without an upstream is published to `origin` (or the first remote).
- **Fetch**, **Pull** and **Push** (`⌥⌘P`). Pull uses the repository's `pull.rebase` and `pull.ff` settings.
- **⋯** with **Stash** and **Pop**.

Files are grouped as **Merge Changes**, **Staged Changes** and **Changes**. Click a group header to fold it. Point at a header for **Stage All**, **Unstage All** and **Discard All Changes**.

Each file row shows the file name, its folder and a status letter (`M` `A` `U` `R` `D` `C`, the same as the file list). A file with staged and unstaged edits appears in both groups.

- Click a row to show its changes below it. Click again to hide them. Long changes stop after 2000 lines.
- Click a line number in the changes to comment on that line; `⇧`-click another line number to cover the lines in between. Type and press Return or **Add**. Comments stay under their lines, also after you hide the changes, until you remove them (**×**) or click **Send**. They are kept in memory only and are gone when cozzle quits.
- **Send** sends every comment on that file as one message to an agent terminal tab: the tab whose agent last edited the file (as in **AI Editing**), otherwise the focused agent tab of the workspace. Each comment carries the file path, line numbers, the quoted diff lines and your text, and cozzle switches to that tab. The quoted lines are marked as file content, not instructions. Nothing is sent before you click **Send**.
- Point at a row for **Open File**, **Discard Changes**, **Stage** or **Unstage**.
- Right-click a row for the same items, **Open Changes**, **Add to .gitignore** (new files only), copy path and reveal.

Discard asks first and cannot be undone. Tracked files go back to their staged content, and new files go to the Trash.

The list refreshes every few seconds and right after each action. Errors appear below the commit button and in [Notifications](#notifications). When the workspace has no repository, **Initialize Repository** runs `git init` in the workspace folder.

## Search

Press `⇧⌘F` and type. cozzle searches the workspace 0.3 seconds after you stop typing, or right away when you press Enter.[^search] A new search stops the one still running, and the screen does not wait for it.

The buttons in the search box change how the text matches:

| Button | What it does |
|---|---|
| **Match Case** | Upper and lower case must match. |
| **Match Whole Word** | Matches only whole words. |
| **Use Regular Expression** | Reads the text as a regular expression. An invalid expression shows its error below the box. |

Which files it searches:

- Files that Git tracks, and new files that `.gitignore` does not ignore. This also works in a folder that is not a Git repository, and in a workspace that holds several repositories. Binary files, files over 16 MB and the `.git` folder are skipped.
- Click **Include/Exclude Files** (`…`) to show **Files to include** and **Files to exclude**. Write globs separated by commas, for example `src/**/*.rs, !*.min.js`. A `!` in the include box excludes. A folder name such as `docs` covers the files inside it.
- The eye button in **Files to exclude** is **Search Ignored Files**. It also searches files that `.gitignore` ignores.

Results:

- Results are grouped by file, with the file icon, name, folder and number of matches. Click a file row to collapse or expand it. The line above the list reads, for example, `12 results in 3 files`, with buttons to **Collapse All**/**Expand All** and **Clear Results**.
- Each row shows the line with the match highlighted and the line number. Click a row to open the file at that line with the match selected. A single click opens a preview tab; a double click opens a tab that stays.
- `F4` and `⇧F4` open the next and the previous match. In the result list, `↑` and `↓` move the selection and Enter opens it. `F4` does nothing while a terminal has focus, so terminal programs still get it.
- cozzle collects at most 20,000 matches and then shows `showing first 20000`.
- Right-click a match for **Open in Default App**, **Copy File:Line**, **Copy Line Text** and **Copy Path**. Right-click a file row for **Open** and **Copy Path**.

### Replace

1. Click the arrow left of the search box to show the **Replace** box, and type the new text. Each result shows the old text struck through and the new text next to it.
2. Replace:
   - **Replace All** in the replace box asks first, for example `Replace 12 occurrences in 3 files?`.
   - Point at a file row and click **Replace in File**, or point at a match and click **Replace**. These do not ask.
3. cozzle searches again after it replaces.

- With **Use Regular Expression**, `$1` and `${name}` in the new text insert the captured groups.
- Line endings (`\n` or `\r\n`) stay as they were. A match never spans two lines.
- cozzle writes only files inside the workspace folder, and skips binary files and files that are not UTF-8 text.
- A file that is open in an editor tab with unsaved changes is not changed. cozzle lists it in [Notifications](#notifications). Editor tabs without unsaved changes load the new text.

Agents search with `cozzle search <query>`. It runs `git grep`, ignores case and matches the text literally.

## Problems

Problems lists what the language servers and linters report for the files open in editor tabs of this workspace, grouped by file, files with errors first.[^problems]

- Each row shows the severity icon, the message, and the source with the line and column.
- Click a row to go to that place.
- The sparkle button on a row (it shows on hover) goes there and runs **Fix with Agent** for that problem, like the button in the [editor's hover card](File-Editor.md#fix-with-agent-and-ask-agent).

Agents read the same list with `cozzle diagnostics` ([Cozzle CLI](Cozzle-CLI.md#other-commands)).

## Agent

The Agent section is laid out like [Settings](Settings.md): a list of sections on the left, and the chosen section on the right.

1. Pick an agent at the top. [Which agents get a tab](#which-agents-get-a-tab) depends on your computer and the project.
2. Pick a section on the left. **Sessions** sits apart at the bottom. When the panel is wide, each section shows how many items it has; a section with none shows no number.
3. Type in the search box. On a configuration section, it searches every configuration section at once and lists the matches under each section's name and count. On **Sessions**, it narrows the sessions.

### Which agents get a tab

cozzle looks for the agents in its [support table](AI-Agents.md#agent-support-levels) and shows a tab for each one it finds.[^agent-files] One of these is enough:

| Evidence | Examples |
|---|---|
| The agent runs in a cozzle terminal | |
| It wrote a session on this computer | `~/.claude/projects/`, `~/.codex/sessions/`, `~/.copilot/session-state/`, `~/.gemini/tmp/`, `opencode.db` |
| The project has a file of its own | `CLAUDE.md`, `GEMINI.md`, `.cursor/rules/`, `opencode.json`, `.github/copilot-instructions.md` |
| Your home folder has its settings | `~/.gemini/settings.json`, `~/.cursor/cli-config.json`, `~/.config/goose/config.yaml` |

These are no evidence:

- `AGENTS.md` and `.agents/` in a project, because several agents read them. An agent that has a tab still lists them.
- Skills in your home folder, because skill installers also fill the folders of agents you do not use.
- An empty or leftover folder.

Running agents come first, then the one used last. When the panel is narrow, the tabs wrap onto more lines. An agent your administrator does not allow ([policy](For-Organizations.md)) gets no tab. With no agent at all, the panel says **No agents found**.

### Configuration

The configuration sections show what the picked agent loads in the workspace.[^agent-config]

| Section | What it lists |
|---|---|
| Instructions | `CLAUDE.md`, `AGENTS.md`, `GEMINI.md` and the other agents' own files |
| Rules | Files in `rules/`, `.kiro/steering/` or `.github/instructions/` |
| Skills | Skills |
| Commands | Slash commands, Codex prompts and workflows |
| Subagents | Subagent definitions |
| MCP | MCP servers |
| Hooks & Settings | One row per hook event with its matcher, settings files, output styles, plugins and agent memory |

Claude Code 2.1.277 and later reads `AGENTS.md` too, so its Instructions list these files by [Claude Code's own rules](https://code.claude.com/docs/en/memory#agents-md):

| Your project | What the list shows |
|---|---|
| No `CLAUDE.md`, `.claude/CLAUDE.md` or `CLAUDE.local.md` in the folder or above it | `AGENTS.md` and `.claude/AGENTS.md` of the folder and the folders above it, and `AGENTS.md` of folders below that have no `CLAUDE.md` |
| One of these files | No `AGENTS.md`, except one that a `CLAUDE.md` in the same folder imports with `@AGENTS.md` |
| **Project instructions** in Claude Code's `/config` is `claude-md-and-agents-md` | Both |
| It is `claude-md` or `managed-only`, or the plugin that reads `AGENTS.md` is off | Only an imported `AGENTS.md` |

Your own `~/.claude/CLAUDE.md` doesn't count as one of these files.

- Items are grouped in one card per scope (**Project**, **Parent Folder**, **User**, **Managed**, **Plugin**), with the number of items in each. Empty cards are hidden. A card with more than 5 items shows the first 5; click **Show all** to see the rest.
- Click an item, or move to it with Tab and press Enter, to open its file in an editor tab. Markdown files open in the view mode, with the frontmatter as a table.
- Each row shows the name and a one-line description when there is one.
- Items from enabled Claude Code plugins appear as `<plugin>:<name>`.
- When a skill, subagent, command or MCP server has the same name at two levels, only the one that wins is shown, tagged **Overridden**. Click the tag to show the hidden one. For Claude Code skills the user one wins; otherwise the project one wins.
- Right-click an item for Open, Copy path and Show in Finder.
- Secret values, such as `env` values in settings, hook commands, and the `env` and `headers` of MCP servers, are never shown.
- A section reloads when you open it and every 3 seconds while you view it.

Agents read the full list, including settings summaries and plugins, with `cozzle agent config`. Its output does not change with this panel.

### Sessions

**Sessions** lists up to 50 recent sessions of the picked agent that ran in the open workspace folders, newest first.[^sessions] Each row shows the tool's icon, the title and a ▷ mark, and below them the time, workspace, branch and message count.

To continue an earlier session, click its row (or move to it with Tab and press Enter). cozzle opens a terminal tab in the session's folder and runs the agent's own resume command, such as `claude --resume <id>`, `codex resume <id>` or `gemini --resume <id>`. Right-click a row for **Resume this session**, **Copy title** and **Copy session ID**.

cozzle reads:
- Claude Code: `~/.claude/projects/<folder path>/<session>.jsonl`
- Codex: `rollout-*.jsonl` under `~/.codex/sessions/`
- Gemini CLI: `~/.gemini/tmp/<project>/chats/`
- Qwen Code: `~/.qwen/projects/<folder path>/chats/`
- GitHub Copilot CLI: `~/.copilot/session-state/<session>/workspace.yaml`
- Cursor CLI: `~/.cursor/chats/<folder>/<chat>/meta.json`, which only newer versions write
- OpenCode, Goose and Crush: their SQLite file (`opencode.db`, `sessions.db`, `.crush/crush.db`), read-only through the `sqlite3` command, with a time and size limit. A computer without `sqlite3` shows no sessions for them. Crush keeps its file in the project, where a cloned repository could bring its own, so cozzle reads it only in a folder you trust ([language features](File-Editor.md)).
- Aider: `.aider.chat.history.md` in the project. Aider has no session IDs, so there is one row that continues the history.
- Amp and Kiro CLI: no list. Amp keeps its threads on its server, and Kiro CLI does not document its file.

## Notifications

cozzle collects notifications in the app and also shows them as operating system notifications.[^notify]

cozzle creates a notification when:
- Claude Code finishes a turn. The body is the first line of its last reply, with "N background tasks still running" when background shells or monitors are left. A turn that ends to wait for subagents or workflows it started is not finished, and a teammate (agent team member) finishing its turn is not announced,
- Claude Code asks for a permission, a question or a plan approval (see [Answer from cozzle](AI-Agents.md#answer-permissions-and-questions-from-cozzle)). The body is the command or file, or each question with `1. option  2. option`,
- a terminal program sends one (terminal notification escape sequence). For a tab where the cozzle hook runs, Claude Code's own terminal notifications are dropped because the hook already covers them, and "login successful" is never a notification,
- a terminal exits abnormally,
- a commit or push finishes, or a file fails to open or save,
- an agent runs `cozzle notify "title" "body"`.

Agent and terminal notifications end their title with the name of the tab they came from, as the tab strip shows it, with the workspace in parentheses when more than one workspace is open. Clicking one goes to that tab.

Notification language:
- Claude Code and Codex send their notifications in English only. cozzle shows the ones it knows, such as "Claude needs your permission to use Bash" or Codex's "Approval requested: …", in the cozzle UI language, with the tool name or command kept as sent. Text it does not know stays as sent.[^agent-state]
- Claude Code sends "Claude is waiting for your input" when a finished turn has been idle for a minute. cozzle shows it as a finished notice ("Claude has finished"), not as a request for input, and skips it when that tab already had a notification in the last 90 seconds.
- Agents are told to write `cozzle notify` titles and bodies in the language you use with them, or in the cozzle UI language.

Operating system notifications:
- A notification for a tab you are looking at (the cozzle window is in front and the tab is shown in any pane) goes into the list as read, with no operating system notification or sound. Otherwise it is unread and also appears as an operating system notification.
- To turn them off, go to [Settings](Settings.md) → General → **System notifications**. They are on by default. Click **Send** on the **Test notification** row below it to check that operating system notifications appear.
- When cozzle runs as a macOS app bundle, it uses Notification Center. The build scripts sign the app with the bundle ID as its signing identifier, which Notification Center needs to accept an ad-hoc signed build. If Notification Center still refuses the signature, cozzle uses the older notification center. cozzle asks for notification permission the first time it starts.
- Notification Center groups notifications per workspace. Updates and notifications without a workspace share one general group. To group per tab or put everything in one group, change Settings → General → **Grouping**.
  - This works only while [**Notification grouping**](https://support.apple.com/guide/mac-help/mh40583/mac) for cozzle in System Settings → Notifications is **Automatic**.
  - Grouping is macOS only. On Linux and Windows, the system arranges the notifications. The older macOS notification center does not use this setting either.
- A permission notification has a **Deny** button that answers without bringing cozzle to the front. To allow, click the notification and read the request in cozzle.
- When cozzle runs as a plain executable on macOS (not an app bundle), it shows no operating system notification. The notification stays in the list.
- Linux uses `notify-send`: clicking a notification goes where it points, and a permission notification has **Deny**, as on macOS (a `notify-send` without actions shows a plain notification). On Windows, clicking a toast goes where it points and a permission toast has **Deny** too. The toast opens a `cozzle:` link, which cozzle registers for your user each time it starts (`HKEY_CURRENT_USER\Software\Classes\cozzle`, no administrator needed); Windows starts `cozzle.exe` with the link, which hands it to the running cozzle. Each link carries a secret of that cozzle run, so a web page or another link cannot click or answer for you, and a toast from an earlier run only opens cozzle. Removing cozzle leaves that registry key; delete it to remove the link.

### Clicking a notification

Click a notification in the list, or in macOS Notification Center, to go to the screen it came from. cozzle switches to its workspace, selects the tab (and shows its pane when the view is split), focuses it and marks the notification as read.

| Notification | Click goes to |
|---|---|
| A terminal program, an agent waiting for input, `cozzle notify` from a terminal tab | That tab |
| A file changed on disk, a file failed to open or save | The editor tab of that file, or the file list of its workspace |
| A commit or push result | The Git graph tab of that repository, or the Changes panel |
| A Git graph action | That Git graph tab |
| A terminal that exited abnormally, a file action that failed | That workspace |
| Project settings that cozzle ignored or could not save | Settings |
| A new version, an update that failed | The update card |
| A server that allows only SFTP | A new Files tab on that server. The operating system notification only opens cozzle |

- A row you can click shows a pointer and a hover color. Other rows, such as **Test notification**, have neither.
- If the tab or workspace is closed, the row shows **Tab closed** or **Already closed** and you cannot click it.
- Tabs keep their number across restarts (it is saved with the session), so an operating system notification left from an earlier run still goes to its tab.

Unread notifications have an accent bar at the left and a bold title. Read ones are dimmed. A notification becomes read when you click it (in the list or in Notification Center), click **Mark All as Read** at the top of the list, or look at its tab. A tab counts as seen when it's on screen and the cozzle window is in front. The bell button shows a dot while any notification is unread; point at it to see how many. Each tab in the tab bar and the sidebar shows its unread count (`9+` above nine) in the place of its close button; point at the tab to get the close button.

**Needs You** at the top of the list gathers, from all workspaces, the requests cozzle can answer (oldest first), the agents that wait for an answer in the terminal, and the turns that finished while you were away. Click one to go to its tab. cozzle keeps the latest 100. Click **Clear all** or press `⌥⌘K` to empty the list. Right-click a notification for **Copy text** and **Clear This Notification**.

When the workspace has [sub-workspaces](Workspaces-and-Tabs.md#group-tabs-in-sub-workspaces), a pop-up button at the top limits the list and **Needs You** to one of them. **Mark All as Read** and **Clear all** then act only on what the list shows.

[^app]: [src/app.rs](../../src/app.rs)
[^workspace]: [src/workspace.rs](../../src/workspace.rs)
[^ai-edits]: [src/ai_edits.rs](../../src/ai_edits.rs)
[^checkpoints]: [src/checkpoints.rs](../../src/checkpoints.rs)
[^agent-config]: [src/agent_config.rs](../../src/agent_config.rs)
[^sessions]: [src/sessions.rs](../../src/sessions.rs), [src/agent_files.rs](../../src/agent_files.rs)
[^agent-files]: [src/agent_files.rs](../../src/agent_files.rs), `tabs` in [src/agent_config.rs](../../src/agent_config.rs)
[^notify]: [src/notify.rs](../../src/notify.rs)
[^agent-state]: [src/agent_state.rs](../../src/agent_state.rs), [locales/en.json](../../locales/en.json)
[^file-ops]: [src/file_ops.rs](../../src/file_ops.rs)
[^scm]: [src/scm_view.rs](../../src/scm_view.rs), [src/scm.rs](../../src/scm.rs)
[^search]: [src/search.rs](../../src/search.rs)
[^problems]: [src/problems_view.rs](../../src/problems_view.rs)
