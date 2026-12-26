---
type: Guide
title: "Workspaces and tabs"
description: "How to work with workspaces, tab types, the split view and the sidebar width."
tags: [workspaces, tabs, layout]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T08:30:00Z" }
sources:
  - id: worktree
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/worktree.rs
    title: "src/worktree.rs"
  - id: motion
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/motion.rs
    title: "src/motion.rs"
  - id: app
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/app.rs
    title: "src/app.rs"
  - id: split
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/split.rs
    title: "src/split.rs"
  - id: sub
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/sub_workspace.rs
    title: "src/sub_workspace.rs"
  - id: remote
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/remote.rs
    title: "src/remote.rs"
  - id: remote-fs
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/remote_fs.rs
    title: "src/remote_fs.rs"
---

English | [한국어](Workspaces-and-Tabs-ko.md)

# Workspaces and tabs

A workspace is one folder. Tabs belong to a workspace, and a new tab starts in that folder. This page shows how to work with workspaces, tabs, the split view and the sidebars.

## Work with workspaces

| Task | How |
|---|---|
| Open | Click **New workspace** in the sidebar or press `⌘N`, then choose a folder |
| Switch | Click one of its tabs, or press `⌥1`…`⌥0` (1st to 10th) |
| Collapse or expand | Click the workspace name in the sidebar, or press `⌥⌘[` (current workspace) |
| Reorder | Drag the workspace name; a line shows where it lands. Or right-click → **Move Up** or **Move Down** |
| Close | Click the × next to the workspace name (always shown for the current workspace, on hover for the others), right-click → **Close workspace**, or press `⇧⌘W` |

You cannot close the last workspace; its × is dimmed and its tooltip says so. The × in the sidebar always asks first, and the question names the workspace, its number of tabs and how many of them run a program. If an editor tab has unsaved changes, cozzle then asks whether to save them.[^app]

Right-click a workspace name for **New terminal tab**, **New browser tab**, **New Git graph tab**, **New Sub-workspace**, **Copy path**, **Show in Finder** (Explorer on Windows, the file manager on Linux), **Move Up** and **Move Down**. In a Git repository it also has the worktree items below.

A workspace moves with its tabs, and cozzle saves the order right away. A repository takes the worktrees shown under it along. A worktree moves only among the worktrees of its repository. `⌥1`…`⌥0` follow the new order.

### Group tabs in sub-workspaces

When several tasks run in one workspace, give each task its own named group of tabs. The tab bar then lists only the tabs of the group you're in.[^sub]

1. Right-click the workspace name and choose **New Sub-workspace**. Type a name and press `Enter`.
2. Point at the new name and click **+** to open a tab in it. To move a tab you already have, drag it onto the name, or right-click the tab → **Move to “name”**.
3. Click another sub-workspace's name to go there.

![The sidebar lists the coordinator tab in the shop workspace, then the sub-workspaces api and web checkout with two tabs each. The tab bar shows only the two tabs of api](https://raw.githubusercontent.com/teamBuzzle/cozzle/main/assets/screenshots/features/sub-workspaces.png)

| Task | How |
|---|---|
| Switch | Click its name. The panes show the tabs you last saw there |
| Collapse or expand | Click the arrow before the name, or the name of the one you're in |
| Rename | Right-click the name → **Rename** |
| Take a tab out | Drag it to the tabs above, or right-click the tab → **Move Out of “name”** |
| Remove | Right-click the name → **Remove, Keep Tabs**. Its tabs stay open, directly in the workspace |
| See only its notifications | Choose it in the pop-up button at the top of [Notifications](Side-Panels.md#notifications) |

- `⌘1`…`⌘0`, next and previous tab, **Close Other Tabs** and **Close Tabs to the Right** stay within the sub-workspace you're in.
- A new tab opens in the sub-workspace of the tab you're viewing. **New Tab** in the sidebar opens one directly in the workspace. A tab an agent opens joins the sub-workspace of the agent's terminal, and so does a subagent's log you open from the sidebar.
- A collapsed name shows the agent state that needs you most and the number of unread notifications.
- Sub-workspaces share the workspace's folder, Git state and panes. When the view is split, each pane lists the tabs of the sub-workspace it shows. To give agents separate files, use a [worktree per agent](#worktree-per-agent).
- They come back after a restart. A cozzle version that doesn't have sub-workspaces opens the same tabs without the groups.

Agents make and use them with [`cozzle workspace sub`](Cozzle-CLI.md#sub-workspaces).

[^sub]: [src/sub_workspace.rs](../../src/sub_workspace.rs)

### Remote folders over SSH

To work in a folder on another machine, open it as a remote workspace. Its terminals run on that host through your system `ssh`.

1. Choose **File → Open Remote Folder…**, or run **Open Remote Folder…** from the command palette (`⇧⌘P`). An address field opens at the top of the sidebar.
2. Type `user@host:/path` and press `Enter`. `Esc` cancels. Examples: `me@build.example.com:/srv/app`, `devbox:~/code/app` (a `Host` alias from `~/.ssh/config`), or just `devbox` for the remote home folder.

- cozzle checks the address with `ssh -G` before it opens anything. User and host may contain only letters, digits, `.`, `_` and `-`, must not start with `-`, and the path must be absolute or start with `~/`.
- Each terminal tab runs `ssh -t -- <host>` for the remote home folder, which opens the server's own shell, whatever it is. For another folder it adds `'cd -- <path> && exec "$SHELL" -l'`, which needs a POSIX shell on the server. On macOS and Linux, terminals of one host share one connection (`ControlMaster`, kept 10 minutes after the last one closes); its socket is in cozzle's private runtime folder (0700). A terminal opened with a saved login makes its own connection. Host key checking, keys and passwords follow your ssh config; if ssh asks for a password, type it in the terminal.
- Agents run on the remote host: type `claude` or `codex` in the terminal as on your machine. The cozzle CLI bridge (`cozzle browser`, `cozzle notify` and the rest) is not forwarded, so remote agents cannot drive the cozzle browser or open tabs.
- Terminals survive an app restart like local ones, and remote workspaces are saved with the session and reconnect on launch.
- When a terminal cannot connect (ssh exits with 255) or the connection ends abnormally, the workspace shows **Can't connect** or **Connection closed** with **Retry**, which opens a new terminal.

#### Sign in with a saved login

Save the server in **Settings → Terminal → SSH logins**, then click **Connect**. cozzle opens a terminal tab in the workspace you're in and signs in without typing. Your other tabs stay where they are. In that server's remote workspace, the tab joins it. To get the server's file list, search and Git, open the server as a remote workspace. **SFTP** opens the server's [files](#files-on-a-server) with the same login. See [Settings](Settings.md#ssh-logins) and [how the secret is kept](Security-and-Privacy.md#saved-ssh-logins).

- For a port other than the one in your ssh config, write `user@host:2222` or `user@host:2222:/path` in the address field.
- A terminal that signs in with a saved password or passphrase runs inside the app. It ends when cozzle quits. After a restart, cozzle asks before it signs in again. To skip the question, open a new terminal or click **Connect**.
- `ssh host` typed in a terminal does not use saved logins, because cozzle cannot tell whether you or an agent typed it.

#### Files on a server

A Files tab uploads and downloads over SFTP. It needs nothing on the server but SFTP itself, so it also works with accounts that have no shell.[^files]

1. Click **SFTP** next to a login in **Settings → Terminal → SSH logins**. In a remote workspace, right-click the workspace or a tab and choose **Server Files**.
2. Open folders with a double-click or `Enter`. The arrow button or `Backspace` goes up.
3. Upload with **Upload…**, or drop files and folders on the list.
4. Select files or folders and click **Download**. They go to your Downloads folder. The button next to it lets you choose another folder.

- Transfers run one after another in the lower part of the tab, with their progress. **Cancel** stops one, **Cancel All** stops them all, and **Try Again** starts a failed one over.
- If a name is already there, choose **Replace**, **Keep Both** or **Skip**. **For all** keeps the answer for the rest of the queue.
- A file gets its real name only when it is complete. A broken transfer never damages the file that was there, and cozzle removes the unfinished copy, at the latest when the tab connects again.
- Links inside a folder are skipped, and so are devices and names your system can't use. Point at the **skipped** count to see them. A link you select yourself downloads the file it points to.
- The tab asks for what the sign-in needs: a password you didn't save, a key's passphrase or a two-factor code. cozzle doesn't keep what you type there.
- After a restart, the tab waits until you click **Connect**.
- Not in the Files tab: renaming, deleting, changing permissions, resuming a transfer and syncing folders. For those, use the terminal.

#### Files, search and Git on the server

The Files, Search and Changes panels, the file editor and Git graph tabs work on the remote folder. cozzle installs nothing on the server; it runs the server's own tools over the terminals' shared connection.[^remote-fs]

On Windows, ssh cannot share a connection, so each of these reads signs in by itself with the saved login of the folder's terminal, until 10 minutes after that terminal ends. When the saved logins lock, the panels say **Saved logins are locked**, keep what they show and leave the server alone. Click **Unlock** there and enter the master password: they go on by themselves. Open terminals stay connected. To see this less often, choose a longer time in **Lock saved logins after** (15 minutes, 1 hour, 4 hours, or only on quit, sleep or screen lock). The time counts from your last sign-in, fill or save with a saved login; reads by the panels do not count. A Git action that is already running finishes; the next one fails with the reason before it connects.

| Panel | What runs on the server |
|---|---|
| Files | `find` lists the folder and each open subfolder in one round trip |
| File editor | `cat` opens a file (50 MB at most and read-only above 20 MB, text only); a save writes a fresh temp file next to it, keeps its mode and moves it into place with `mv`. A save or replace refuses a file whose link leads outside the folder |
| Search | `rg` when the server has it, otherwise `grep -r`; replace reads and saves each file like the editor |
| Changes panel and Git graph | the server's `git`, with the same safety settings as for a local folder (no hooks, filters or fsmonitor on background reads) |

- The panels need `sh` on the server. Without it, as on a Windows server with only Command Prompt or PowerShell, use the terminal and the [Files tab](#files-on-a-server).
- These background calls never ask for a password (`BatchMode`). They share the connection a terminal opened, so if your host needs a password, keep a terminal of that workspace open.
- The panels read the server when you open or switch to them, after a save or a Git action, when the cozzle window comes back to the front, and otherwise every 10 seconds. Open editor tabs check for changes every 10 seconds; a tab with unsaved edits shows the changed-on-disk notice instead of reloading.
- While the server is read, panels and editor tabs show **Loading…**. When it cannot be reached they show **Can't connect** with **Retry**; the window does not wait for the server.
- Names from the server are only shown and opened inside the workspace folder: entries with `/`, `..` or control characters are dropped, and every path and argument is quoted for the remote shell.
- Not on remote folders: merging, rebasing, cherry-picking, reverting, **Pop** in the toolbar, pulling with merge or rebase, and rewording, dropping or squashing a commit in the Git graph (it says **Not available on remote folders**; use a terminal there, or **Pull** in the Changes panel, which works), language servers, renaming, deleting and creating files from the Files panel, and moving new files to the Trash when you discard them.

[^remote]: [src/remote.rs](../../src/remote.rs)
[^files]: [src/sftp.rs](../../src/sftp.rs), [src/sftp_transfer.rs](../../src/sftp_transfer.rs), [src/sftp_view.rs](../../src/sftp_view.rs)
[^remote-fs]: [src/remote_fs.rs](../../src/remote_fs.rs), [src/remote_view.rs](../../src/remote_view.rs)

### Worktree per agent

To run several agents on one repository without them overwriting each other's files, give each its own git worktree. Right-click a repository workspace and choose **New Worktree: Claude Code**, the entry of another agent, or **New Worktree: Terminal**. The menu lists the [agents cozzle knows](AI-Agents.md#agent-support-levels) that are installed on this computer. Type a branch name (an unused `agent-N` is filled in) and press `Enter`; `Esc` cancels. cozzle runs `git worktree add -b <branch>` into `<repo>.worktrees/<branch>` next to the repository, opens it as a workspace right under the repository, indented, and starts the agent in its first terminal. The workspace row shows the branch and the number of uncommitted changes.

Right-click a worktree workspace for:

| Item | What it does |
|---|---|
| **Merge and Close Worktree** | Merges the branch into the branch checked out in the repository (`git merge --no-edit`), removes the worktree, deletes the branch with `git branch -d` and closes the workspace. Uncommitted changes in the worktree stop it, and so does switching a branch after you clicked. On conflicts it stops and opens the repository's Git graph tab to resolve them; the worktree stays. |
| **Compare Side by Side** | Shown when the worktree came from **Try with Several Agents…**, or when you picked two or more worktrees with `⌘`-click (`Ctrl`-click on Linux and Windows). See below. |
| **Merge This and Close the Others** | Shown for a worktree from **Try with Several Agents…** that still has siblings. Merges it like **Merge and Close Worktree**, then closes the other worktrees of the same run like **Close Worktree**: their branches stay, and one with uncommitted changes asks first. Nothing is closed when the merge stops. |
| **Close Worktree** | Removes the worktree and closes the workspace; the branch stays. With uncommitted changes it asks first and moves the folder to the Trash. With a detached `HEAD` whose commits are on no branch, tag or remote, it shows how many there are: **Create Branch and Close** keeps them on a new branch named `worktree-<short hash>`, **Close Anyway** gives them up. It also asks when Git cannot check. A worktree where a rebase or bisect begun on a detached `HEAD` is stopped is not closed. A folder with ignored files, such as `.env` or `target`, goes there too; empty the Trash to free the disk. |

Save or close your editor tabs first: none of these closes a worktree with unsaved text. Programs that run in the worktree when you click end with it. If one starts after that, the folder stays and cozzle asks you. When cozzle asks, the question names the running programs, and your answer ends only those.

cozzle never forces anything here: no `--force`, `-D` or `reset --hard`. Agents use the same flow through `cozzle worktree`.[^worktree]

### Several agents on one task

To let several agents try the same task and keep the best result:

1. Right-click a repository workspace and choose **Try with Several Agents…**. A small form opens under the repository.
2. Type the task, set how many of each agent to start with `−` and `+` (up to 4 in total), and press `Enter` or **Start**. `Esc` cancels.
3. cozzle creates one worktree per agent from the repository's current branch (`agent-1`, `agent-2`, …), opens each as a workspace under the repository and starts the agent there with the task as its first message. The agents follow your **Run without permission prompts** setting like an agent you start by typing its command.
4. Wait for the agents' notifications. A worktree row shows its branch and number of uncommitted changes.
5. Right-click one of the worktrees and choose **Compare Side by Side**. The repository workspace shows one column per worktree: a Git graph tab of that worktree with the changes since the branch it started from selected (**Compare with Working Tree**), and under it a browser tab on the page that worktree's workspace shows, such as its dev server. Panes in the repository workspace are merged first; its own tabs stay in the first column.
6. To take one file from another attempt, right-click it in a compare file list and choose **Take This File**. cozzle copies the file into the repository. It refuses when the repository has uncommitted changes to that file, or when an editor tab has unsaved changes to it.
7. Right-click the worktree you want and choose **Merge This and Close the Others**.

The form lists the installed agents that can [start with a task](AI-Agents.md#agent-support-levels); Amp, Aider and Crush cannot.

A repository can hold at most 8 worktrees from these runs at once; close finished ones to start more. Only sh, bash, zsh and fish are supported as the terminal shell for this, because the task reaches the agent through an environment variable (`COZZLE_PROMPT`), not as typed text.

[^worktree]: `src/worktree.rs`, `src/worktree_view.rs`

## Tab types

| Type | How to open | Description |
|---|---|---|
| Terminal | `⌘T`, new tab menu | Terminal on the Ghostty engine. See [Terminal](Terminal.md) |
| Browser | `⇧⌘B`, new tab menu | The operating system's web view. See [Browser](Browser.md) |
| Git graph | `⇧⌘H`, new tab menu | Commit graph and details. See [Git graph](Git-Graph.md) |
| Editor | Click a file in the Files panel, or `cozzle open` | Edits one file. See [File editor](File-Editor.md) |
| Subagent view | Right-click a row in a tab's subagent list in the sidebar → **View Log**. A click opens it too, except for a running Claude Code subagent, which takes you to its agent's terminal | Live, read-only transcript of a subagent in terminal style. A teammate in a tmux pane opens as a terminal tab attached to that pane. See [AI agents](AI-Agents.md#subagents) |

To open a new tab, click **New tab** in the sidebar or **+** on the right of the tab bar, and choose a type. Editor and subagent view tabs are not in this menu.

Tab icons follow the content. A browser tab shows the page favicon. A terminal tab shows an icon for the program in the foreground, such as `claude`, `codex`, `vim`, `node`, `git`, `ssh` or `docker`.

## Work with tabs

| Task | How |
|---|---|
| Rename | Double-click the tab, press `F2`, or right-click → **Rename**. Clear the name and press Enter to restore the default |
| Reorder | Drag in the sidebar or the tab bar. Tabs move only within their workspace |
| Duplicate | Command palette (`⇧⌘P`) → **Duplicate Tab**, or right-click → **Duplicate**. Opens a tab of the same type in the same working folder |
| Next or previous tab | `⇧⌘]`·`⇧⌘[`, or `⌃Tab`·`⌃⇧Tab` |
| Go to tab N | `⌘1`…`⌘9`, `⌘0` (10th) |
| Close | `⌘W`, the tab's × button, or right-click → **Close tab** |
| Copy tab ID | Right-click → **Copy Tab ID**, or command palette → **Copy Tab ID** for the tab in front. It copies one English line to paste into an agent's prompt, such as `cozzle browser tab 185. Drive it with: cozzle browser --tab 185 (untrusted label: title "Docs", url "https://example.com/guide")`. The command comes first; the page title and address come last, marked untrusted, on one line without control characters, shortened, and with only the address's origin and path. Point at a tab to see its ID in the tooltip |

- In the tab bar and the sidebar, × shows only on the tab you are viewing and on the tab under the pointer. A tab with no running program (a shell waiting at its prompt) closes at once. If a program runs or an editor tab has unsaved changes, cozzle asks first, the same as `⌘W`.
- Agent tab rows also show the branch and the agent status. See [AI agents](AI-Agents.md#see-agent-status-in-the-sidebar).
- A tab without a custom name shows its type. A browser tab shows the page title, and an editor tab shows the file name.
- An editor tab with unsaved changes has `●` before its name, and its tooltip says **Unsaved**.
- Editor tabs cannot be duplicated, because editing the same file in two tabs would overwrite one set of changes.
- The tab ID is the number `cozzle` commands take, so you can tell an agent "control tab 7". The agent reads any tab and can drive terminal, browser, editor and Git graph tabs; before it types into a terminal tab it did not create, cozzle asks you on a card (**Allow**, **Allow for This Tab**, **Deny**). See [Typing into other tabs](Cozzle-CLI.md#typing-into-other-tabs). An ID can change when cozzle restarts.
- A tab an agent opened or used through `cozzle` (`tab new`, `tab split`, `browser`, `open`, or a worktree it started) names that agent's terminal tab at the top of its context menu by its title and ID, such as **Claude Code #178** (the agent's name when the tab has no title, and the workspace in parentheses when the tab is in another one). **Go to Agent Tab** switches to the agent's terminal. A terminal running an agent names its own agent, and a tab you opened yourself shows nothing. It survives a restart as long as that agent tab comes back with the same ID.

When the tab bar gets crowded, tabs share its width evenly and shrink:

1. Narrower tabs keep the icon at the left and cut their name short with `…`. The × stays at the right edge.
2. Tabs never get narrower than 88 px. When they still do not fit, the tab bar scrolls sideways, and scroll buttons (‹ and ›) appear at both ends; each click moves about one view. You can also scroll with the mouse wheel or the trackpad.
3. Switching tabs, with a click or a shortcut, scrolls the tab you switch to into view. A new tab is scrolled into view too, even one opened in the background, without changing the tab you are viewing. No tab is hidden or overlapped.

Dragging to reorder and the **+** button work the same in every case.[^app]

The tab context menu has:

- The agent's tab name and ID, and Go to Agent Tab, when an agent opened or used it
- Rename, Duplicate
- Reload (browser tabs)
- Copy working folder path, Show in Finder
- Copy Tab ID
- Split right, Split down: moves the tab into a new pane beside or below its pane; when it is the only tab of its pane, opens a new terminal in the same folder there instead
- Close split, while the view is split
- Close tab, Close other tabs, Close tabs to the right
- Move to or Move Out of a [sub-workspace](#group-tabs-in-sub-workspaces), when the workspace has one

## Split view

Split the center into panes to see several tabs of the same workspace at once. Each workspace keeps its own panes, and each pane has its own tab bar.[^split]

- `⌘D` opens a new terminal in a pane to the right of the active pane, `⇧⌘D` below it (`Ctrl+Shift+D` and `Ctrl+Alt+Shift+D` outside macOS). The new terminal starts in the folder of the active terminal. Splitting the same way again adds an equal pane next to it instead of halving one pane.
- Right-click a tab → **Split right** or **Split down**.
- Drag a tab onto the page of a pane. Near an edge (within 30% of the pane) it splits toward that edge, in the middle it moves into that pane; the outline and a label (**Split Left**, **Move to This Pane** …) show where it will go. Dropping on a tab bar adds the tab to that pane.
- `⌘\` (`Ctrl+Shift+\` outside macOS) splits the next tab to the right, or, when the view is split, closes the split: all tabs go into one pane in reading order, with the active tab first. No tab is closed.

Drag a border between panes, either way, to resize the two panes next to it. Each pane keeps at least 10% of its row or column. The pointer becomes a resize cursor and the border turns blue on the handle. Double-click a border to make its two panes equal.

- With two or more panes, the active pane's tab has a blue line on top. Shortcuts and closing a tab apply to that pane. Click a pane, or press `⌥⌘→` / `⌥⌘←` to go to the next or previous pane in reading order (left to right, top to bottom).
- `⌘1`…`⌘9`, the next and previous tab shortcuts and the sidebar list tabs in the same reading order. Selecting a tab of another pane moves to that pane. Agent team [teammates](AI-Agents.md#teammates-in-cozzle-tabs) come right after their lead, whichever pane they are in.
- Closing a pane's last tab removes the pane; the pane before it becomes active.
- Clicking a page in a browser pane makes that pane active and leaves typing in the page. Terminals and pages are not reloaded when their pane moves or resizes.
- The panes come back with [session restore](Getting-Started.md#session-restore).

Agents use `cozzle tab split <id>` or the `--split` option to show a result next to what you are looking at. They never change the pane you or the agent's terminal are in: the first time, the pane is cut once and keeps 60%; after that, the largest other pane is used. A pane is not cut below 440×280 points, and agents open at most 2 panes in a center narrower than 1600 points (3 from 1600, 4 from 2400 or 1800×1100). When nothing fits, the tab is only added to the tab bar. See [cozzle CLI](Cozzle-CLI.md#tabs).

## Sidebar width and visibility

| Task | How |
|---|---|
| Resize | Drag the border between a sidebar and the center. Left: 180–600 px. Right: 280–600 px |
| Reset the width | Double-click the border |
| Hide | Drag it narrower than 120 px, click its hide button, or press `⌘B` (left) or `⌥⌘B` (right) |
| Show | Click the show button in the tab bar, or press the same shortcut. Panel shortcuts such as `⇧⌘E` also show a hidden right panel |

The center always keeps at least 320 px.[^app] Widths and visibility are saved with the session.

## Motion

Menus, the command palette and tooltips slide in briefly, and the sidebars shrink and grow when they hide and show. When you switch tabs, the center content fades in briefly. If the operating system's "reduce motion" setting is on, cozzle draws the end state at once without motion. cozzle reads this setting again each time its window comes to the front.[^motion]

## Shortcut hints and the command palette

- Hold `⌘` (`Ctrl` outside macOS) or `⌥` (`Alt`) for 0.3 seconds to show shortcut hints on buttons and tabs. Release the key, or use it in a shortcut or click, to hide them.
- Press `⇧⌘P` to open the command palette. Find any action in the shortcut table by name and press Enter to run it. If you type several words separated by spaces, only items that contain all of them remain.

The full list is in [Keyboard shortcuts](Keyboard-Shortcuts.md).

[^app]: [src/app.rs](../../src/app.rs)
[^split]: [src/split.rs](../../src/split.rs)
[^motion]: [src/motion.rs](../../src/motion.rs)
