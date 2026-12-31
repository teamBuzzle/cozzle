---
type: Guide
title: "AI agents"
description: "How cozzle works with Claude Code and Codex: the added guide, subagents, permissions, keeping awake and the usage display."
tags: [agents, claude-code, codex]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T12:00:00Z" }
sources:
  - id: cli
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/bin/cozzle-cli.rs
    title: "src/bin/cozzle-cli.rs"
  - id: agent-guide
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_guide.md
    title: "src/agent_guide.md"
  - id: subagents
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/subagents.rs
    title: "src/subagents.rs, src/subagent_view.rs, src/subagent_panel.rs"
  - id: agent-config
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_config.rs
    title: "src/agent_config.rs"
  - id: notify
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/notify.rs
    title: "src/notify.rs"
  - id: usage
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/usage.rs
    title: "src/usage.rs"
  - id: agent-state
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_state.rs
    title: "src/agent_state.rs, src/workspace.rs, src/app.rs"
  - id: agent-cli
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_cli.rs
    title: "src/agent_cli.rs"
---

English | [한국어](AI-Agents-ko.md)

# AI agents

This page is for people who use Claude Code or Codex in cozzle terminals. It covers how to start an agent, what cozzle adds to it, how to watch subagents, and the permission and usage displays.

When you start Claude Code or Codex in a cozzle terminal, cozzle tells the agent how to use cozzle. The agent then uses the [`cozzle` command](Cozzle-CLI.md) to drive the browser tab you are looking at, read other terminals' logs, and open files in editor tabs to show you.

Install Claude Code and Codex and sign in to them yourself. cozzle only starts them.

## Start an agent

Run it in a cozzle terminal as usual:

```sh
claude
claude "Find what's broken on the login screen"
codex
```

## What cozzle adds

cozzle terminals (when the shell is zsh, bash or sh) define `claude` and `codex` shell functions. Only when they start an interactive session, they put the arguments below in front, and keep your own arguments after them.[^cli]

| Tool | Added arguments | When |
|---|---|---|
| Claude Code | `--append-system-prompt-file <short cozzle note>` and `--plugin-dir <cozzle plugin>` | Always. If the plugin folder cannot be written, the full guide instead |
| Claude Code | `--permission-mode bypassPermissions` | [Skip permission prompts](#skip-permission-prompts) is on, you typed the command in a terminal (input and output are both the terminal), and you did not choose a permission mode yourself (`--permission-mode`, `--allow-dangerously-skip-permissions`, `--dangerously-skip-permissions`, `--cloud`, `--teleport`) |
| Codex | `-c developer_instructions=<short cozzle note>` | Always |
| Codex | `--dangerously-bypass-approvals-and-sandbox` | Skip permission prompts is on, you typed the command in a terminal, and you did not pass that option, `--yolo`, `--approve-for-me` (`--not-so-yolo`), `--full-auto`, `-s`/`--sandbox` or `-a`/`--ask-for-approval` yourself. Codex refuses to start with the bypass flag next to `-a` or `--approve-for-me` |

Subcommands such as `claude mcp list`, `claude update`, `codex login`, `--version` and `--help` get nothing. To run the original command without the guide, use `command claude` or `command codex`.

The short note (three sentences) says that the `cozzle` command controls the app, that web pages go through `cozzle browser`, and to read the cozzle skill or `cozzle guide` first. Your own `--append-system-prompt` and `--plugin-dir` are kept and added to it.

The full guide is a skill. cozzle writes a Claude Code plugin for each cozzle version to `${XDG_DATA_HOME:-~/.local/share}/cozzle/claude-plugin/<version>/` (folders mode 700, files mode 600): the `cozzle` skill (`skills/cozzle/SKILL.md`), whose short description is all a session loads until it needs the body, the agent status hooks (`hooks/hooks.json`), and the module that [opens a subagent](#type-to-a-subagent) (`hooks/open-subagent.js`). Your `~/.claude` settings are not changed. Inside the skill, read-only commands (`cozzle guide`, `status`, `tab list`, `tab read`, `browser snapshot`, `text`, `markdown`, `find`, `extract`, `changes`, `info`, `tabs`, `screenshot`, `console`, `network`, `git status`, `git log`, `agents`, `agent config`, `settings`), `cozzle notify` and `cozzle browser press` (keys and shortcuts such as `Enter` or `Meta+A`) run without a permission prompt; `press Enter` can submit the focused form. Commands that run commands or scripts, pick page elements or sign in still follow your permission settings. For Codex, **Settings → Agent → Codex skill → Install** puts the same skill in `~/.codex/skills/cozzle` (or under `CODEX_HOME`). It changes only a folder that cozzle created, which it marks with a `.cozzle-managed` file.

The cozzle guide is the same as [`src/agent_guide.md`](https://github.com/teamBuzzle/cozzle/blob/main/src/agent_guide.md) in the repository. Print it in a terminal with `cozzle guide`. Its main rules:[^agent-guide]

- `browser snapshot` ends with what to try next: the page's WebMCP tools (`pageTools`) and a saved login for the site (`savedLogin`).

- Check web pages in the cozzle browser tab instead of starting a separate browser.
- Do not keep adding tabs. Reuse a tab for the same purpose with the same `--name`.
- Show what the user needs to see now in the next pane with `--split`. For things the user does not need to watch, such as logs and builds, only create the tab.
- Start dev servers and builds in their own terminal with `cozzle tab new terminal --name <name> --run <command>`, and read the log with `tab read`.
- When the answer is about something visible on a page, point at it with a box and a label without being asked.
- Show file locations by opening them with `cozzle open <file> --line N` instead of writing the path.
- When a page needs a sign-in, do not ask for the password. Ask the user to sign in in the cozzle browser.
- Do not close the browser tab the user is looking at or move it to another address.

## Subagents

Subagents that Claude Code starts with its Agent (Task) tool, sub-agents that Codex starts with `spawn_agent`, and the subagents of Gemini CLI, Qwen Code, GitHub Copilot CLI and OpenCode appear in the left sidebar, below the terminal tab that started them. Agent team teammates appear in the same list, whether they run in [cozzle tabs](#teammates-in-cozzle-tabs) or in tmux panes.[^subagents]

- Each row shows the name (the Agent tool's `description`, the teammate name, or for Codex the agent's nickname, else the first line of its task) after a mark for its state (below); the state has no word on the row, so the name keeps the room. The tooltip shows the type (the Agent tool's agent type or the Codex role), what the state means, how long it took and how long ago it ended.
- A subagent that another subagent started sits right below its parent, indented one step per level (up to 3). When the parent row is hidden because it finished, the child moves left. The list shows working and waiting subagents, the others for 5 minutes after their last activity, and those with an open log tab.
- The state comes only from records that say so, never from a quiet log:

| State | Mark | When |
|---|---|---|
| **Working** | blue spinning ring, like the tab's own **Working** | No finish record yet, the agent process of the tab that owns it is alive, and it is really working. A foreground subagent works while the tab's turn is active. A background subagent (or one another subagent started, or a Codex sub-agent) does not depend on that turn: it works when its log was written in the last 10 minutes, or while it waits on a command or background job of its own, however long that takes. |
| **Needs Input** | yellow raised hand | Working, and one of its permission requests or questions waits for you. |
| **Done** | gray check | The description file's finish mark, the `SubagentStop` hook, a `SubagentStop` hook line or a finished reply at the end of its log, once every background shell, agent or monitor it started has reported back. For Codex, the end of its turn. |
| **Failed** | red circled cross | Its log ends on an API error (a rate limit, for example). For Codex, an error in its turn. |
| **Cancelled** | gray slashed circle | Its log ends with an interruption (`Esc`), or it was stopped from the task list. For Codex, an interrupted turn. |
| **Unknown** | gray question mark | No finish record, and it is not working by the rule above: the process that ran it is gone (it was killed, or the session was resumed by a new process), or it is a foreground subagent and the tab's turn is over, or it is one of the others and has been quiet for 10 minutes with nothing of its own pending, also while the tab's turn goes on. A Claude Code subagent is also **Unknown** when it was cut off while it waited for the model: its request has no answer, while the agent that started it got answers 30 minutes later or more. It is not shown as working or done, its time stops at its last record, and it leaves the sidebar 5 minutes after that record. |

- A finish mark written before the log's last turn belongs to an earlier run of the same subagent; when it gets more work, it is working again. A Codex sub-agent likewise works again when a new turn starts.
- Click the list header to collapse or expand the list. The header shows the count and how many are working.
- Click a running Claude Code subagent to open it in its agent's terminal, where you can [type to it](#type-to-a-subagent).
- Click any other row to show its log or its tmux pane beside its lead's pane. The first one opens to the right of the lead; when another subagent or teammate of the same lead is already in a pane, the next one stacks below it. Clicking a row whose tab is already shown goes to that pane.
- Right-click a row for **View Log**, or **Close Log Tab** when its tab is open.

### Type to a subagent

While a Claude Code subagent works, you can open its conversation in the terminal of the agent that started it and send it messages.

1. Click the subagent's row in the sidebar. It opens in the agent's terminal, and its name appears above the message box.
2. Type your message and press Enter. It goes to this subagent.
3. To go back, press ↑ or ↓ until **main** is selected in the list, then press Enter.

A click also opens a subagent that another subagent started, one that is not in the visible part of the list, and one of two with the same name.

If it can't open in the terminal, its live [log](#subagent-view) opens beside the terminal instead. A line says what to do:

| Line | Why | What to do |
|---|---|---|
| **Here's its log. To type to it, send or clear your message, then click again** | Your unsent text would go to the subagent with the next Enter | Send or delete the text, then click the row again |
| **Here's its log. To type to it, answer the request first, then click again** | A permission request or a question waits for you | Answer it, then click the row again |
| **It didn't open in the terminal, so here's its log. To type to it, pick it with ↓ below the message box, then press Enter** | One of the cases below | Press ↓ until the subagent is selected, then press Enter |

The last line shows in these cases:

- Claude Code is older than 2.1.333.
- The session runs without cozzle's plugin: you started it before you updated cozzle, with `command claude`, or in a container.
- Mods are turned off in Claude Code (`disableAllHooks`, `--safe-mode` or your organization's settings).
- Another subagent is open or a row of the list is selected, and the session has an [artifact](https://code.claude.com/docs/en/artifacts) or you move a cursor through the conversation (`Shift+Left`).
- Your `keybindings.json` uses Ctrl+^ or Ctrl+], the keys cozzle opens it with.
- You pressed a key in the terminal right after the click, or Claude Code didn't answer. cozzle tries for up to three seconds.

cozzle presses only Ctrl+^ and Ctrl+], never an arrow key or Enter. In a permission request or a question these two keys do nothing, so a click never answers one. If another plugin has a button for Ctrl+] (`app:openArtifact`), Claude Code may press that one.

- In the list, `x` stops the selected subagent. While a subagent is open, Esc can stop it too.
- Click another row right after the first, and the last one opens.
- For up to a few seconds, `cozzle tab send` can't type into that terminal.
- A finished subagent, one of a workflow, and one of Codex or another agent show their [log](#subagent-view) instead.
- Checked with Claude Code 2.1.295 to 2.1.358. Opening with one click was checked with 2.1.339 and 2.1.358.[^subagents]

### Subagent view

The view tab shows a subagent's log beside its agent. Open it with **View Log** in the row's right-click menu, or by clicking a subagent that has finished or belongs to an agent other than Claude Code. It shows the transcript the way the Claude Code screen does, in the terminal font and colors:

- `>` the request, `⏺` answers and tool calls such as `Bash(cargo test)`, and `⎿` the first 3 lines of each tool result with `… +N lines` for the rest. Failed results are red.
- New lines appear as they are written (the visible view rereads the log every 0.4 seconds). The view follows the end of the log only while you are at the bottom. Scroll up to stop following; **Jump to bottom** resumes it. A long run shows its last 400 steps.
- The header shows the description (cut with … when long), the agent type, its state, and a **Read-only** badge, because this tab only shows the log. To write to a running Claude Code subagent, [click its row](#type-to-a-subagent). You can select and copy text.
- Until the log has lines, the view shows the description and **No activity yet**. When the log file does not exist at all, it says **No transcript file · it isn't written when session saving is off**.
- When the subagent is done, the last line shows **Done · took** and the elapsed time. Once it has ended (done, failed or cancelled), the tab stays open and the log is no longer reread.
- Subagent view tabs are not restored when cozzle starts again.
- The view only reads log files. Closing it does not stop the subagent.

### Teammates in cozzle tabs

A cozzle terminal outside a real tmux tells programs that they run in tmux (`TMUX=cozzle,…`, `TMUX_PANE=%<tab>`), so Claude Code agent teams (`teammateMode` `auto` or `tmux`) open each teammate as a terminal tab instead of a tmux pane. The `tmux` in cozzle's command folder handles only the pane commands Claude Code uses (`split-window`, `respawn-pane`, `send-keys`, `select-pane -T`, `kill-pane`, `display-message`, `list-panes`; layout and color commands succeed without doing anything) and passes everything else, such as `tmux` or `tmux attach` that you type, to the real tmux.

- A teammate tab opens in a pane beside its lead's pane, and later teammates of the same lead stack below it. The pane you type in stays focused. Click the tab to type in it.
- In the sidebar, a teammate has no tab row of its own. It is a row in the list under its lead's tab, with its own subagents indented below it.
- Teammate tabs are not saved in the session, and closing the lead's tab closes them. Only teammates may be changed or closed this way.
- Programs that see `TMUX` wrap notifications, titles and clipboard writes in tmux passthrough; the terminal host unwraps them, so they work as before. 24-bit color stays on (`CLAUDE_CODE_TMUX_TRUECOLOR=1`).

The mark in front of the name shows the state:

| State | Mark | When |
|---|---|---|
| **Working** | blue spinning ring | It works, or one of its subagents still does |
| **Working**, with its turn over | gray clock | Its turn is over, but a background command or subagent of its own still runs |
| **Needs Input** | yellow raised hand | It waits for your answer |
| **Done** | gray check | It has worked and now waits for new instructions, or its Claude Code has quit |
| **Failed** | red circled cross | It stopped on an error, such as a rate limit |
| **Unknown** | gray question mark | It has only just started, or cozzle can't tell whether it still works |

| To do this | Do this |
|---|---|
| Show a teammate's terminal | Click its row, or go through the tabs with the next and previous tab shortcuts. They follow the order of the sidebar |
| Move it to another pane | Drag its row onto the pane |
| Rename it, close it, copy its tab ID | Right-click its row. It has the menu of a tab |
| Hide the rows | Click the list header. The teammates keep running, and the header still shows a raised hand when one waits for you and the number of unread notifications |
| Close every finished teammate | Click the list button at the right end of the list header. It shows only while a teammate is **Done** |

The list button doesn't ask first, because finished teammates have no work running. cozzle reads each state again right before it closes the tab, so a teammate that has just got new instructions stays open. One that failed stays open too. Agents do the same with `cozzle tab close-finished <lead's tab ID>`.

### Pictures in Claude Code

Claude Code draws small pictures in its fullscreen conversation, and cozzle terminals show them (checked with 2.1.358).

| What Claude Code has | What you see |
|---|---|
| An image you attached | A small picture (2.1.353 and later) |
| An image file it read | A small picture (2.1.353 and later). At most three when it reads many at once |
| An `Image` from a mod, a plugin that adds to Claude Code's own screen | The picture |
| An image or a path in its answer | The path as text. [Rest the pointer on it](Terminal.md#see-an-image-by-its-path) to see the image |

Click a small picture to enlarge it, and click it again to make it small. To turn the small pictures off, put `export CLAUDE_CODE_IMAGE_THUMBNAILS=0` in your shell startup file and start Claude Code in a new terminal.

- Claude Code doesn't draw pictures with every account and terminal by itself, so cozzle sets `CLAUDE_CODE_IMAGE_THUMBNAILS=1` for the conversation and `CLAUDE_CODE_FORCE_TERMINAL_IMAGES=1` for mods. A value you set in your shell startup files stays. cozzle removes both variables when you start the real tmux from a cozzle terminal. Unset them before you start Claude Code inside GNU screen.
- A picture can have thin lines between its rows.
- The pictures come back after an app restart. If one stays empty, press `Ctrl+L` in Claude Code to draw the screen again.

### Teammates in tmux panes

With agent teams and `teammateMode` set to `tmux` (or `auto` inside tmux), each teammate is a full Claude Code session in a tmux pane. Clicking such a row opens a terminal tab that runs `tmux attach` to that pane, so you see and type into the teammate's real terminal.

- When the lead runs outside tmux, as in a cozzle terminal, Claude Code puts the panes on its own tmux server `claude-swarm-<lead pid>`. cozzle attaches with `tmux -L claude-swarm-<pid> attach-session -t <pane>` and selects the pane.
- When the pane is on your own tmux server, cozzle attaches read-only (`-r`) so it does not change your tmux session.
- Detach with tmux's usual key (`Ctrl-b d`) or close the tab. The teammate keeps running.

cozzle reads subagent logs under `<config folder>/projects/<folder>/<session>/subagents/` and teammate panes from `<config folder>/teams/session-<first 8 characters of the session id>/config.json`. The config folder is `CLAUDE_CONFIG_DIR`, or `~/.claude` when it is not set. The view tab reads only `agent-*.jsonl` under a `subagents` folder in `<config folder>/projects`, or Codex `rollout-*.jsonl` under `<Codex folder>/sessions`, or the records of the other agents in the table below; paths with `..` or links that lead outside those folders are refused.

| Agent | Subagent record | Counts as finished when |
|---|---|---|
| Gemini CLI | `~/.gemini/tmp/<project>/chats/<session>/<id>.jsonl` | its `complete_task` call succeeded |
| Qwen Code | `~/.qwen/projects/<folder>/subagents/<session>/agent-<id>.jsonl` and `.meta.json` | the `status` in the `.meta.json` file says so |
| GitHub Copilot CLI | events with an `agentId` in `~/.copilot/session-state/<session>/events.jsonl` | a `subagent.completed` or `subagent.failed` event |
| OpenCode | sessions with a parent in `~/.local/share/opencode/opencode.db`, read with `sqlite3` | its last reply has a finish reason or an error |

For these four, cozzle takes the session from the agent's [hook](#agent-support-levels), so the list starts with the first hook event of a session. It was checked in December 2026 with Gemini CLI 0.73.0, Qwen Code 0.30.2, GitHub Copilot CLI 1.0.127 and OpenCode 1.19.6. Gemini CLI does not record the subagent's name, so the row shows its task.

To find the session of a tab, cozzle uses the session file Claude Code writes for its process, the cozzle hook record, or `--resume`/`--session-id` in the command line. When several running Claude Code processes report the same session (the same `--resume` id typed in several terminals), only the one started last owns it. The other tabs show no subagents, state, **Done** or notifications from that session, its AI edits and context usage show only for the owner's tab, a notification opens the tab whose process sent it, and on restart only one tab resumes that session. A Claude Code process that left none of these (one started before cozzle 0.5.0, for example) gets the session log in its folder that was first written after the process started and before any other Claude Code process started in the same folder, but only when exactly one log matches and no other process uses it. Otherwise the tab shows no subagents rather than another tab's.

For Codex, cozzle finds the tab's session log from the file the Codex process keeps open, then looks in `$CODEX_HOME/sessions` (default `~/.codex/sessions`) for logs whose first line names that session (or one of its sub-agents) as `parent_thread_id`. Each sub-agent has its own log there. When Codex copies the parent's conversation into the start of that log, the view leaves the copy out. When Codex stores the task encrypted, the view starts with the sub-agent's first step instead of the request.

Agents read the same list with `cozzle agents`.

## See background sessions

On macOS and Linux, you can follow the Claude Code sessions you sent to the background. When you send one with `/background`, `←` or `claude --bg`, its row appears in the sidebar, below the tabs of the workspace that contains its folder. You see whether it works or needs you without opening anything.

| Icon | State | How long the row stays |
|---|---|---|
| Spinner | Working | Until it ends |
| Hand | Needs Input | Until you answer |
| Check | Done | While Claude Code keeps its process, about an hour after the last turn |
| Error | Failed | Until you open or stop it, or 48 hours after it started once its process is gone |

- Click the row to open the session in a terminal tab that runs `claude attach`. When a tab already shows the session, a click never makes a second one. While a tab shows it, that tab stands for the row.
- Close the tab and the session keeps running. Its row comes back.
- Right-click the row and choose **Stop Session** to end its work. cozzle asks once. The conversation stays, and `claude attach <id>` continues it.
- You get a notification when a session starts to need you, finishes or fails while no tab shows it. The switches under **Settings** for tab notifications apply.
- Answer its permission requests and questions in that tab. cozzle shows no card for them.
- An agent can't remove the [worktree](Workspaces-and-Tabs.md#worktree-per-agent) of a session that works or waits for you.

Claude Code runs the sessions itself, so they go on when you quit or restart cozzle. When the computer shuts down, Claude Code stops them and marks them as failed. Open one to continue it.

cozzle reads the list with `claude agents --json --all`, the way Claude Code supports. One call takes about 0.05 seconds. cozzle calls it only when the files of a session changed, at most every 10 seconds while its window is in front and every 30 seconds while it isn't. When nothing changed, it checks a session that still has a process every 5 minutes, only while the window is in front. If you never used background sessions, it never calls Claude Code.

Windows isn't supported: cozzle can't see there which program is in front of a terminal, so it couldn't tell which tab shows a session.

Sessions whose folder isn't in an open workspace have no row. `cozzle background` lists them too. Claude Code versions without `claude agents --json --all`, and settings that turn off agent view, show no rows. When you turn agent view off while cozzle is open, the rows go after about 15 minutes.

## View the agent configuration

The [Agent section](Side-Panels.md#agent) of the right panel shows, for each agent found on your computer or in the project, the instructions, rules, skills, commands, subagents, MCP servers, hooks and settings that load in the workspace, one section each. For Claude Code, that includes the `AGENTS.md` files [it reads](Side-Panels.md#configuration). Agents read the full list with `cozzle agent config` and open this section for you with `cozzle panel agent`.[^agent-config]

## Give every agent your rules

Write rules once in **Settings → Agent → Agent rules**, and every agent you start in cozzle gets them. Use it for how you want work done, for example "delegate work to subagents" or "keep docs in `docs/`", also in folders that are not code repositories.

| Field | Applies to |
|---|---|
| All workspaces | Every agent cozzle starts |
| This workspace | Agents started in the workspace in view; added after the rules for all workspaces, so they win where the two disagree |

- cozzle adds the rules when it starts Claude Code, Codex, Qwen Code or Goose, through the same channel as its own note (`<user_rules>`). Other agents don't get them.
- A change reaches agents you start next. Running sessions keep what they got.
- Each field holds up to 4,000 characters. Empty fields add nothing.
- The rules live only in your `~/.config/cozzle/settings.json` (`agentRules`, `workspaceAgentRules`). A project's `.cozzle/settings.json` can't set them, so a repository can't put instructions into your agents.
- Agents read the rules with `cozzle agent rules`. When an agent changes them (`cozzle agent rules set`), cozzle shows you the old and new text and waits for your answer. See [Cozzle CLI](Cozzle-CLI.md).

## Skip permission prompts

[Settings](Settings.md#agent) → Agent → **Run without permission prompts**. It is **off** by default. If your `~/.config/cozzle/settings.json` already says `"bypassPermissions": true`, that stays.

When it is on, the agent does not ask before each file change or command. For Codex, it also turns off the sandbox. It applies only when you type `claude` or `codex` in a terminal. Permission prompts and the sandbox stay on for a `claude -p` or `codex exec` that an agent runs with its own shell tool, and for commands with piped input or output. cozzle reads the setting each time you start an agent, so a change applies to the next start, also in terminals that are already open. Options that you pass yourself always win. A workspace settings file can only turn this setting off.

## Skip cozzle's cards in that mode

[Settings](Settings.md#agent) → Agent → **Allow agents without permission prompts at once**. It is **on** by default.

An agent that runs without permission prompts can already run `git push` or delete a file with its own shell. So when it asks cozzle for the same thing, cozzle allows it at once instead of showing a request card, and adds an entry to Notifications.

| Allowed at once | Still asks |
|---|---|
| `cozzle git`, `pr`, `files`, `media`, `worktree take/merge/remove`, `checkpoint restore`, `language install/retry` | Settings, browser data and sessions, saved logins and passkeys, extensions, the browser engine, Notifications, updates, typing into other tabs, `debug eval/watch/break`, container tabs, `language trust/local` |

Claude Code still asks about some tools in that mode, for example about a Bash command it can't read for sure. cozzle answers those requests with **Allow** at once: you get no card and no system notification. Notifications keeps one entry per tab and tool with the five newest requests, and the [audit log](For-Organizations.md#audit-log) records each one. The requests below still wait for you. A line on the card says why, such as **This command may delete files outside the working folder**. Questions and plans have no such line.

| Request | Why |
|---|---|
| A question, a plan approval or a tool of an MCP server | You have to choose, or Claude Code takes the answer only from you |
| A request that is too long to reach cozzle whole | Nobody can see all of it |
| A PowerShell command, except [a removal in the working folder](#removals-in-the-working-folder) | PowerShell has many other names for a removal, which cozzle doesn't look for |
| A shell command that names a removal (`rm`, `rmdir`, `unlink`, `git clean` or `-delete`), also inside quotes, except [a removal in the working folder](#removals-in-the-working-folder). On Windows also one that names `cmd`, `powershell` or `pwsh` | Claude Code runs an ordinary removal without asking in that mode. One it still asks about may delete a whole root, home, top-level or working folder. cozzle looks only at the text of the command: this guards against accidents and is no security boundary |
| Any tool that a `PreToolUse` hook asks about (`permissionDecision` is `ask`) | You, a plugin or your organization set the hook up to get your answer |
| Any tool, when one of the session's settings has a `permissions.ask` rule or turns on `permissions.blockReadsOutsideWorkingDirectories` or `isolatePeerMachines` | These settings make Claude Code ask you in every mode |
| Any tool of an agent in a [container](Agent-Containers.md) | cozzle can't check the mode from outside the container |
| Any tool of another agent or session in the same terminal | cozzle checks only the agent in front |

cozzle checks the mode of the agent in front of the terminal that sent the command or request. What the command or request says about its mode never skips a card:

| Agent | Counts as running without prompts when |
|---|---|
| Claude Code | It was started with `--permission-mode bypassPermissions` or `--dangerously-skip-permissions`, and the newest mode in its session log is `bypassPermissions`. When cozzle can't read that log or finds no mode in it, you get the card. You also get it as soon as the line below the message box, or a hook of Claude Code, names another mode. After you press Shift+Tab, you get the card until you send a prompt in the mode without permission prompts. That covers requests that already waited too. A session started with `--allow-dangerously-skip-permissions` always gets the card. So does a session whose Bash sandbox (`sandbox.enabled`) is on in any of its settings, or whose settings cozzle can't read |
| Codex | Its latest turn in the session record has no approvals and no sandbox (`danger-full-access`) |

On Windows, this works for Claude Code's `cozzle` commands and for requests of its background subagents that reach cozzle. Claude Code's own requests, also those of its subagents, reach cozzle only when you started it with the [`claude` shell function](#what-cozzle-adds). Command Prompt, PowerShell and a shell set as `bash.exe` don't have that function, so Claude Code asks in the terminal there.

cozzle can't see on Windows which program is in front of a terminal. It checks the agent that sent the command or request instead, so requests of a Claude Code that you sent to the background are allowed at once too.

These always get the card on Windows:

| What asks on Windows | Why |
|---|---|
| Claude Code with a prompt in the terminal, when its request reaches cozzle | The Windows console doesn't let Claude Code tell cozzle when its prompt is up |
| Codex | cozzle can't find its session record there |
| Claude Code in a terminal where another Claude Code or Codex runs too | cozzle can't tell which one is in front |
| Claude Code that npm's script started in Git Bash | The script cuts the link between Claude Code and the terminal |
| Any agent with `persistentTerminals` off | cozzle doesn't know the terminal's shell |

After you leave that mode (for example with Shift+Tab in Claude Code), commands and requests ask again. A workspace settings file can only turn this setting off. An organization turns it off together with **Run without permission prompts** ([For organizations](For-Organizations.md)).

### Removals in the working folder

An agent without permission prompts can delete files in its working folder without a card. You choose how much in [Settings](Settings.md#agent) → Agent → **Their deletions inside the working folder** (key `bypassRemovals`):

| Step | Value | What cozzle allows at once |
|---|---|---|
| **Always ask** | `"ask"` | No deletion |
| **Allow plain rm and rmdir** | `"basic"` | One `rm` or `rmdir` with written-out paths, at the start or after one `cd`. macOS and Linux only |
| **Allow more commands** (default) | `"wider"` | Also one `unlink`, `find … -delete` or `git clean`, checks such as `[ -d dist ]` before the removal, and variables the command sets itself. On Windows, plain `rm`, `rmdir`, `Remove-Item`, `del` and `rd` |

These deletions skip the Trash. An agent can delete files you made and haven't committed, and you can't get them back. Choose **Always ask** if you keep such files in the folder. That includes files Git ignores, such as `.env`: `rm` and `find … -delete` don't look at `.gitignore`.

cozzle reads only the text of the command. A script or another program that the agent runs can delete files anywhere without a card.

A wider step written into the settings file has no effect until you choose it here or allow `cozzle settings set` on the request card. A stricter step in the file counts at once. cozzle notes it when it reads the file, so changing the file back doesn't loosen it. This guards against an edit of the settings file alone, by hand, by sync or by an agent. It doesn't guard against:

- a program that also changes `removals.approved` next to the settings file
- a stricter step that was written and changed back before cozzle read it, for example while cozzle was closed

`cozzle settings get bypassRemovals` prints the step in use. An organization can [limit the step](For-Organizations.md#keys).

In every step, all that goes has to be inside one of these folders:

- the folder the session works in
- a folder you added with `--add-dir`, or with an absolute path in `permissions.additionalDirectories` of your own `~/.claude/settings.json`
- the session's own scratchpad folder, when its path has the session's ID and only you can write in it

Commands that could hide a second removal can't follow it: with a variable, `$(…)`, a backtick, `~/…`, a pattern where the name of a program could be, a brace list without `/` (`{a,b}`), or a program that runs a text or another command (`bash`, `eval`, `source`, `xargs`, `env`, `sudo`, `time`, `awk`, `sed`, `python -c`, `find -exec` and the like). A backslash, a comment or a redirection before the name of a program gets the card too. A shell with a script file (`bash scripts/build.sh`) passes when it comes right after the removal.

Whatever cozzle can't read for sure gets the card. These examples start in the working folder, on macOS and Linux:

| Command | Plain rm and rmdir | More commands |
|---|---|---|
| `rm -rf dist && npm run build` | Allowed | Allowed |
| `cd ./app && rm -rf .next` | Allowed | Allowed |
| `rm -f *.log`, `rmdir logs 2>/dev/null` | Allowed | Allowed |
| `rm -rf dist .cache` | Allowed | Allowed |
| `[ -d dist ] && rm -rf dist`, `echo Cleaning && rm -rf dist` | Card | Allowed |
| `OUT=dist; rm -rf "$OUT"` | Card | Allowed |
| `unlink app.sock` | Card | Allowed |
| `find . -name '*.pyc' -delete`, `find dist -type f -delete` | Card | Allowed |
| `git clean -fd`, `git clean -fd dist` | Card | Allowed |
| `git clean` with `-x`, `-X`, `-i`, `-e` or two `-f` | Card | Card. Nobody gets ignored files such as `.env` back, and two `-f` delete repositories inside the folder |
| `rm -rf dist; rm -rf .cache` | Card | Card. Only one removal passes. List the paths in one `rm` instead |
| `mkdir -p tmp && rm -rf dist`, `npm run clean && rm -rf dist` | Card | Card. The first command can change files, and cozzle judges paths by the files that are there now |
| `rm -rf "$OUT"` with a value from elsewhere, `$(…)`, `~`, `{a,b}`, `xargs rm`, `sudo rm`, `bash -c '…'`, loops | Card | Card |
| `rm -rf .`, or `rm -rf *` in the working folder | Card | Card. It's the whole working folder |
| `rm -rf .git`, or a folder with its own `.git` | Card | Card |
| `rm -rf ../other`, or a path that leads outside through a link | Card | Card |

With **Allow more commands**:

- Before the removal, only commands that change no file can come: `cd` to a folder that starts with `/` or `./`, `echo`, `ls`, `pwd`, `true`, `test -d`, `-e` or `-f`, and an assignment to a common name (`OUT=dist`, `BUILD_DIR=build`). Any command that isn't a removal can come after it.
- `find` needs a folder and ends with `-delete`. It can have `-name`, `-iname`, `-type`, `-empty`, `-size`, `-mtime`, `-mmin`, `-maxdepth` and `-mindepth`, and `-not` before a name or path. You get the card when a name could match Git's own files or the folder has more than 50,000 entries.
- `git clean` gets the card when another of the session's folders is inside the folder it cleans, or when the agent's environment sets `GIT_DIR`, `GIT_WORK_TREE`, `GIT_COMMON_DIR`, `GIT_INDEX_FILE` or a variable that starts with `GIT_CONFIG`. The same goes when a file that Claude Code runs before each command (`CLAUDE_ENV_FILE`, or one that a hook wrote for the session) contains `GIT_`. cozzle doesn't look into your shell's startup files.

On Windows, these rules apply:

| Shell | Allowed at once with **Allow more commands** |
|---|---|
| Git Bash | `rm` and `rmdir` with a path from the current folder |
| PowerShell | One `Remove-Item`, `del`, `erase`, `rd`, `rmdir`, `rm` or `ri` with one path and `-Recurse`, `-Force`, `-Path`, `-LiteralPath` or `-ErrorAction`, also after `cd`. Nothing can follow it |

There, patterns, `..`, `cmd /c` and a folder that contains a link get the card.

## Prevent sleep while working

[Settings](Settings.md#agent) → Agent → **Prevent sleep while agents work**. It is on by default.

While Claude Code or Codex is working in a cozzle terminal, the screen does not turn off and the computer does not sleep. Background work that is left after a turn (the gray clock) counts as work, also a dev server that never ends. A background session counts only while a tab shows it. An agent that waits for your answer is not working. It ends 30 seconds after the last agent stops working, or right away when you turn the setting off.

If you quit with **Keep Running in Background** (see [Terminal](Terminal.md#terminals-survive-restarts)), the terminal host takes over: while no cozzle app is attached and an agent is working, it runs `caffeinate -i -w <host pid>` on macOS, `systemd-inhibit --what=sleep` on Linux, or the PowerShell helper below on Windows (the system stays awake, the screen may turn off).

| Operating system | Method |
|---|---|
| macOS | `caffeinate -dims` |
| Linux | `systemd-inhibit --what=idle:sleep`, ending when cozzle exits |
| Windows | A PowerShell helper that calls `SetThreadExecutionState` until cozzle exits |

## Get notified when work is done

When an agent runs `cozzle notify "title" "body"`, the notification goes to the cozzle list and also appears as an operating system notification. The agent guide tells agents to use it only for finished work and requests for confirmation, not for every progress step, and to write the title and body in the language you use with them (or the cozzle UI language from `cozzle settings get language`). English notifications that Claude Code and Codex send themselves are shown in the cozzle UI language when cozzle knows the text. To turn it off, see [Notifications](Side-Panels.md#notifications).[^notify]

## Answer permissions and questions from cozzle

When Claude Code asks for a permission, a question (`AskUserQuestion`) or a plan approval, cozzle gets it at once from a `PermissionRequest` hook, about 6 seconds before Claude Code's own notification, and shows a card at the bottom right while you are not looking at that terminal. Its header says which workspace and tab asked. A permission shows everything the tool receives, such as the whole command, or the file and its change. When it is taller than the card, **Allow** works only after you scroll to its end; a question shows its options once, as rows with their descriptions; more requests wait behind it, oldest first, and are also listed in **Needs You** at the top of [Notifications](Side-Panels.md#notifications). The operating system notification has a **Deny** button only, and shows the tool with its command, file or host, never file contents or other arguments; click it to open cozzle and answer there.[^cli]

- While Claude Code runs without permission prompts, cozzle answers most of its requests for you and shows no card. [Skip cozzle's cards in that mode](#skip-cozzles-cards-in-that-mode) lists the ones that still wait for you. For a prompt in the terminal, cozzle types the answer about a second after the prompt comes up. You get the card when Claude Code reports no prompt within 5 seconds, and right away on Windows. While another request in that terminal waits for you, the 5 seconds don't start. While you look at that terminal, they don't start either as long as it's scrolled up or has a message you haven't sent. cozzle answers once you scroll to the end or send the message. If the terminal is scrolled up, a card says so. Versions before 2.1.295 never report a prompt.
- **Allow**, **Allow for Session** (when Claude Code offers a rule), **Deny**, or an option row. In a multiple-choice question the rows toggle a check and **Submit** sends the checked ones. After clicking the card, `1`–`9` pick (or toggle) an option, `↑` `↓` move, `Space` toggles and `Enter` picks or submits. cozzle answers by typing in that terminal, one key every 0.15 seconds: `1`, `2`, `Esc`, or the option numbers, and `Tab` and `Enter` to submit a multiple choice. Claude Code ignores a hook's answer while its own prompt is shown. Questions with several parts, options without a number (10 or more) and a request behind an older prompt in the same terminal list the options in the card and offer only **Go to Terminal**.
- A plan has two ways to allow it. The first button lets Claude Code go on by itself and names the mode, which depends on how you started the session. The second asks you about each edit.

  | Button | What Claude Code does | When you see it |
  |---|---|---|
  | **Allow, auto mode** | Goes on in auto mode | In an ordinary session |
  | **Allow, no permission prompts** | Goes back to running without permission prompts | When the session was started that way |
  | **Allow, accept edits** | Lets edits pass without a question. Commands still ask | When auto mode is turned off |
  | **Allow, confirm edits** | Asks you about each edit | Always |

- For a plan, cozzle reads the options in the terminal and types the number of the one you chose. An option it doesn't know gets no button. When cozzle can't read the options, or you've started to type feedback on the plan, choose in the terminal with **Go to Terminal**.
- **Go to Terminal** shows the tab that asked, switching workspace if needed. **×** (or `Esc` after clicking the card) hides the card without answering; Claude Code keeps waiting in its terminal and the request stays in **Needs You**.
- The card and the update card stack in one column at the bottom right, requests on top, so they never overlap. In a low window the update card waits until you have answered. On Windows the update card lies at the bottom of the left sidebar when that is open and at least as wide as at the start, because a web page is hidden while a card lies over its place.
- A request longer than 16,000 characters is cut, so the card offers no **Allow**: answer it in the terminal. A card that has just come up also takes no **Allow** for a moment. Hidden characters and long gaps in a request are written out. When Claude Code offers a rule, the card lists what **Allow for Session** would also allow, and names the place in brackets when the rule is kept after the session.
- The card and notification name the agent running in the tab that asked (Claude Code, Codex and so on), or say **The agent** when cozzle cannot tell. A [checkpoint restore](Side-Panels.md#checkpoints) an agent asks for with `cozzle checkpoint restore` uses the same card.
- Subagents running in the background ask only through the hook; there is no prompt in the terminal and keys would land in your input box. cozzle answers those through the hook, and shows their card even while you look at the tab.
- The card goes away as soon as the request is no longer pending: you answered in the terminal or the turn ended (Claude Code's next hook event for that tool, `Stop`, `StopFailure`, `Interrupt`, `UserPromptSubmit` or `SessionEnd`, or OSC 7501 saying it waits no more), the hook ended or its connection closed, or the tab closed. Its notification goes from the list too. A hook still running for a request that went away is told to stop. After you answer on the card, the same request within about 30 seconds shows no new card. The hook waits up to 20 seconds at a time and asks again with the same request; a card that is not asked again within 8 seconds goes away. Between those, the buttons are off and the card says **Answer in the terminal**, since the prompt may have changed; they come back when the hook asks again. The buttons are off the same way, and cozzle types nothing, while Claude Code reports (OSC 7501) that its prompt is not on the terminal; they turn on when the prompt comes up. Since 2.1.339 Claude Code also holds its prompt back while its input box has a message you haven't sent. The buttons are off then too, and the card says **The terminal has an unsent message. Send it, clear it or press Ctrl+S there to answer**. `Ctrl+S` puts the message aside. cozzle finds that message by reading the end of the terminal, and types nothing before it has read it. If that terminal is in view but scrolled up, the card says **The terminal is scrolled up. Scroll to its end to answer**. **Go to Terminal** always works. A request you can answer now gets the card before an older one you cannot, so a card with its buttons off never covers one that works. The notification's **Deny** follows the same checks.
- When cozzle is not running, is an older version or the input is not understood, the hook prints nothing and exits 0, so Claude Code asks as usual. It does nothing for `claude -p` and the SDK.
- Qwen Code, GitHub Copilot CLI and OpenCode: their permission requests show the same card with **Allow** and **Deny**, and cozzle answers through the agent's own hook as its decision (see [Agent support levels](#agent-support-levels)); nothing is typed. The card shows even while you look at that tab, because Qwen Code and GitHub Copilot CLI wait for the hook before their own prompt. **Go to Terminal** ends the hook without a decision, so the agent asks in its terminal as usual. A request not answered within 15 minutes is denied; cozzle never allows one by itself. When cozzle is not running, the hook prints nothing and the agent asks in its terminal. Their questions stay in the terminal.

## See agent status in the sidebar

Each sidebar tab row where Claude Code or Codex runs shows the Git branch of that terminal's working folder, such as `main`. A worktree shows its own branch. A detached HEAD shows the first 7 characters of the commit. Point at it to see the full text in a tooltip.[^agent-state]

The tab icon itself also changes to show what the agent is doing; point at it for the meaning:

| Mark | Meaning |
|---|---|
| Blue spinning ring | The agent is working on a turn. With reduce motion on, the ring stays still |
| Gray clock | The turn is over, and commands, monitors, subagents or workflows still run in the background. The tooltip names them and says for how long each has run |
| Yellow raised hand | The agent waits for you, for example for a permission. The tooltip shows what it asks, in the cozzle UI language when cozzle knows the text. When it asks for a permission or an answer, cozzle also sends a notification after 1.5 seconds, unless a card already announced it. An idle prompt after a finished turn is not a wait. The notification is removed when the wait ends, and a notification for a closed tab no longer counts as unread. Claude Code, the [agents with cozzle hooks](#agent-support-levels), and [other agents](#other-terminal-agents) that send a notification or ring the bell |
| Gray check | The agent finished while you looked at another tab. The tab gets its own icon back when you open it |

An idle tab raises no alert. A notification or **Done** comes only from something that happened in that tab's own Claude Code: a permission or question, a turn that ends after you sent a prompt since cozzle started, or a failure. These never raise a notification:

- Claude Code's reminder after a minute at the prompt ("waiting for your input")
- a dialog such as a picker (it is not a request)
- a turn that ends before you send a prompt, in a session you resumed or a background agent woke (the hook records your last prompt)
- output the terminal redraws while the agent is quiet

A **Done** mark needs a **Working** state that a hook or the terminal state reported, not output alone.

### Background commands and monitors

The commands and monitors that Claude Code runs in the background have a row each under the tab, with the terminal icon. Point at one to see how long it has run. Click it to go to the terminal, then type `/tasks`: Claude Code shows the output there and stops it with `x`. cozzle does not type that for you, since it could land in text you have not sent. The rows go within 2 seconds after the work ends. Subagents keep their own rows ([Subagents](#subagents)), and `cozzle agents` lists both.

Claude Code calls itself working for as long as something runs in the background, and for as long as a teammate is in its team. cozzle takes the end of the turn from the hooks instead and the list of what is left from OSC 7501 (2.1.326 and later) or the `Stop` hook. A teammate alone never keeps the lead's mark on, because it has a row and a state of its own. Claude Code reports no start for a turn that a teammate's message leads, so cozzle finds that message at the end of the session log.

A tab that shows a background session has the same marks. `claude attach` only passes on the screen of the session, so cozzle reads the hooks and the session file of the process that runs it.

If the `Stop` hook gets lost, the end of the session log still tells that the turn is over. When nothing names what is left then, you see the gray clock without names.

In an [agent container](Agent-Containers.md) cozzle knows only what the hooks tell. The clock and the rows come from the last `Stop` hook. Work you stop with `/tasks` stays listed until the next turn. After `Esc` or a lost `Stop` hook, the title that Claude Code gives the terminal ends the ring within a few seconds, or within about 12 when it happens right before a tool runs. The tab then doesn't say **Done**, since a command cozzle doesn't know of may still run. With `CLAUDE_CODE_DISABLE_TERMINAL_TITLE` set, the ring stays until the next event.

Claude Code 2.1.295 and later report their state with a terminal sequence (OSC 7501) to terminals that answer its query. The cozzle terminal host answers it, so this state comes first when it is there. Otherwise cozzle uses hooks: the cozzle plugin (or, when the plugin cannot be written, the same `--settings` that sets the [status line](#usage-and-context-display)) adds a `cozzle-cli agent-hook` hook for `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `Notification`, `Stop`, `SessionStart`, `SessionEnd`, `SubagentStop` and `PermissionRequest`, and in the plugin also for `Interrupt` (Claude Code 2.1.335 and later; older versions skip it) and `StopFailure` (an API error ended the turn). Claude Code runs these together with your own hooks. Except for answers to permission requests from a background subagent, the hook prints nothing and always succeeds, so it never changes what Claude Code does. The hook state comes before `<config folder>/sessions/<pid>.json`, which stays busy while teammates are alive, with two exceptions: a turn stopped with `Esc` sends no hook before 2.1.335, so a session file that turns idle ends it (cozzle also checks whether the last turn in the session log is an interruption), and a session file that turns busy after a question means you answered in the terminal. `shell` in the session file (only background commands left) means that the turn is over. A `SessionStart` after a compaction keeps the current state. The status is checked every 2 seconds.[^cli]

Codex 0.163.0 and later, Goose 1.56 and later, Qwen Code 0.27.0 and later (in its default terminal UI) and OpenCode 2.x send the same sequence without asking. The terminal host passes it on only while one of them is the terminal's foreground program, and it comes before their hooks and the output estimate. Older versions stay on their other signals.

When neither is there, for example a Claude Code started before cozzle 0.5.0 or with `--resume` outside cozzle, and for Codex, cozzle watches the terminal output instead. An agent redraws its screen many times a second while it works and is quiet at the prompt, so the tab shows **Working** after output in two checks in a row and goes back after 3 seconds of quiet. Output within 0.3 seconds after you type, resize or focus the terminal does not count. When a hook says Claude Code is idle but output keeps coming for more than 5 seconds, the tab shows **Working**, in case a hook was missed. Output does not count while the agent itself says that it rests (OSC 7501 or the session file). **Needs Input** comes only from Claude Code's own state, from the hooks of an [agent with cozzle hooks](#agent-support-levels), or from [another agent](#other-terminal-agents)'s own notification or bell.

## Usage and context display

The status bar shows this only while an agent runs in a cozzle terminal. It refreshes every 15 seconds.[^usage]

```
● Claude  Opus 5.5 medium ⚡   5h 77% [■■■■□]   Weekly 93% [■■■■■]   Context 50% [■■■□□]
```

Each limit and the context get a short name and a small battery with the percent inside it. The **Usage gauge** setting chooses what the battery shows: **Remaining** (the default) fills by the part left, and **Used** fills by the part used. The fill color always follows the part left: green, orange at 20% or less left, red at 10% or less left. Hold the pointer on one to see its full name, the percent with the shown mode (`5h 40% left` or `5h 60% used`) and when it resets, such as `Resets in 3h 12m`. The fill moves to a new value in 200 ms, or at once when the system reduce motion setting is on.

Claude shows every limit the status line has: 5-hour, weekly, a weekly limit per model (`seven_day_opus` becomes **Opus weekly**), and extra usage (`spend_limit`, shown as **Extra usage $used/$limit**). Model keys cozzle does not know are left out. Limits stay at their last reported value between reports, also when Claude Code leaves one out of a session's status line, and a value older than 5 minutes adds when it was reported to its tooltip (`as of 12m ago`), because other sessions may have used more since. After its reset time, a limit doesn't disappear: it shows as unused, and its tooltip says that it reset, until Claude Code reports the new value with its next reply.

Limits don't show in these cases:

- No Claude Code runs in a cozzle terminal. The whole **Claude** entry is hidden then.
- Claude Code has reported no limits for this configuration folder (`CLAUDE_CONFIG_DIR`) in the last 7 days. Another folder can belong to another account, so its limits don't show.
- A limit reset, and Claude Code then reported your other limits without it, as after a change of plan.

When no limits were ever reported, for example with an API key, an older Claude Code, `claude -p` or your own `--settings`, no battery shows instead of a 0% one; hold the pointer on the agent name to see why. Some models, such as Fable, have a weekly limit that the status line does not include yet. cozzle then shows only the model name, and its tooltip says to check the limit with `/usage` in Claude Code.

Claude Code keeps a conversation in a [prompt cache](https://code.claude.com/docs/en/prompt-caching) for five minutes or an hour after its last request. When that time is over, the tooltip of the tab adds **Prompt cache expired, next message uses more**, because Claude Code then sends the whole conversation to be cached again. cozzle takes the time from the `prompt_cache` field of the status line (2.1.251 and later) and shows nothing when the field is missing. Agents see it as `cache` in `cozzle tab list`.

| Item | Source |
|---|---|
| Model | The Claude Code status line (see below): its model name, effort level and ⚡ for fast mode. If it is missing or older than the log, the model ID from the latest session log in that terminal's working folder |
| Remaining context | The Claude Code status line. Otherwise, the token count of the last response in the same log. For Claude, the window is taken as 200K, or 1M when the model name contains `[1m]` or the count is over 200K (an estimate) |
| Claude limits | `rate_limits` in the Claude Code status lines of all sessions with the same configuration folder, however old (status files are kept 7 days). For each limit, the value that came last counts. An idle session that only draws its status line again changes nothing |
| Codex limits | The `rate_limits` values (`primary`, `secondary`) in the Codex session log, with their reset times. A new session keeps the last values until its first report |

For Claude Code, cozzle starts `claude` with `--settings` that sets its status line command to `cozzle-cli statusline`. That command saves the status line JSON of each session to `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/`, then runs your own status line command, if you set one, and shows its output. cozzle reads no sign-in token and sends no request for usage.[^cli]

Gemini CLI, Qwen Code and OpenCode show their model and context left from their [cozzle hooks](#agent-support-levels) after each finished reply, next to the Claude and Codex entries, without plan limits.

When the same tool runs in several terminals, the tab you are viewing comes first. What the status line files hold and which status line command runs is in [Security and privacy](Security-and-Privacy.md#how-cozzle-gets-claude-usage).

## Continue a session

- **When cozzle restarts**: cozzle saves the session IDs that were running in terminals and continues them in the same tab with `claude --resume <id>` or `codex resume <id>`. See [Session restore](Getting-Started.md#session-restore).
- **Other agents**: see [Other terminal agents](#other-terminal-agents).
- **To pick an earlier session**: in [Sessions](Side-Panels.md#sessions) of the Agent section, click its row.

## From the file editor

**Fix with Agent** on a problem and **Ask Agent** on a selection send code to the session running in this workspace, or to a one-off read-only run when none runs. See [File editor](File-Editor.md#fix-with-agent-and-ask-agent).

## Agent support levels

What cozzle can show for an agent depends on what the agent documents. cozzle uses an agent's hooks or plugins only through files of its own that it hands over at launch, with a documented flag or environment variable; it never edits your configuration or the repository's.[^agent-cli]

| Agent | Working / Needs Input / Done | Model and context in the status bar | Permission requests | Subagents in the sidebar | Restored after restart |
|---|---|---|---|---|---|
| Claude Code | Exact (OSC 7501 and hooks) | Model, context, plan limits | Card with **Allow** / **Deny** / options | Yes | Its session ID |
| Codex | Exact (OSC 7501, 0.163.0+), else output and its notifications | Model, context, limits | Notification, **Go to Terminal** | Yes | Its session ID |
| Gemini CLI | Exact (hooks) | Model, context | Notification, **Go to Terminal** | Yes | Its session ID |
| Qwen Code | Exact (hooks, OSC 7501) | Context | Card with **Allow** / **Deny** (questions in the terminal) | Yes | Its session ID |
| GitHub Copilot CLI | Exact (hooks, plugin) | No | Card with **Allow** / **Deny** in its default mode (questions in the terminal) | Yes | Its session ID |
| OpenCode | Exact (plugin in 1.x, OSC 7501 in 2.x) | Model, context | Card with **Allow** / **Deny** (questions in the terminal) | Yes | Its session ID |
| Goose | Exact (OSC 7501, 1.56+), else output and the bell | No | Bell only | No | Latest session |
| Amp, Aider | Output and the bell | No | Bell only | No | Latest session |
| Cursor CLI, Kiro CLI, Crush | Output and their notifications, when you turn them on | No | Notification only | No | Latest session (Cursor CLI, Kiro CLI, Crush) |

Starting an agent from cozzle, its session list, checkpoints and the cozzle note:

| Agent | Starts with a task | Sessions in the Agent panel | Checkpoints | cozzle note |
|---|---|---|---|---|
| Claude Code | `claude -- <task>` | Yes | Yes | Yes |
| Codex | `codex -- <task>` | Yes | No | Yes |
| Gemini CLI | `--prompt-interactive=<task>` | Yes | Yes | With the extension |
| Qwen Code | `--prompt-interactive=<task>` | Yes | Yes | Yes |
| GitHub Copilot CLI | `--interactive=<task>` | Yes | Yes | Skill (macOS and Linux) |
| OpenCode | `--prompt=<task>` | Yes | No | No |
| Cursor CLI | `cursor-agent -- <task>` | Yes | No | No |
| Goose | `run --interactive --text=<task>` | Yes | No | Yes |
| Kiro CLI | `chat -- <task>` | No | No | No |
| Aider, Crush | No: only a run that answers once and exits | Yes | No | No |
| Amp | No: only through a pipe | No | No | No |

- **Starts with a task** is what **[Try with Several Agents…](Workspaces-and-Tabs.md#several-agents-on-one-task)** and `cozzle worktree new --agent <id> --prompt` use. Every agent can start in a [new worktree](Workspaces-and-Tabs.md#worktree-per-agent) without a task.
- [Checkpoints](Side-Panels.md#checkpoints) need a hook that runs before the first edit of a turn.
- Checked in December 2026 against each agent's documentation. The options of Gemini CLI 0.73.0, Qwen Code 0.30.2, GitHub Copilot CLI, OpenCode 1.x and Cursor CLI are also in their `--help`; those of Goose and Kiro CLI come from their documentation only.

How cozzle hands over its hooks, and why the others stay on the estimate:

- **Gemini CLI**: newer versions (seen in 0.73.0) skip a system defaults file in a folder root does not own. Install **Settings → Agent → Gemini CLI extension**, which carries the same hooks, to get exact state there. Without the extension, `GEMINI_CLI_SYSTEM_DEFAULTS_PATH` names a cozzle settings file with hooks for `BeforeAgent`, `BeforeTool`, `AfterTool`, `Notification` (`ToolPermission`), `AfterAgent`, `SessionStart` and `SessionEnd`. Gemini CLI adds hook lists from every settings layer together, so your own hooks still run. The model and token count come from the last reply in the chat record that `AfterAgent` names; the context window is taken from the model name (1M for Gemini 2.x and 3). No Gemini CLI hook can approve a tool: `BeforeTool` can only deny or force a prompt, and runs before Gemini CLI's own policy decides whether to ask, and the `Notification` hook only observes. So the request stays in the terminal. When the machine has its own system defaults file (`/Library/Application Support/GeminiCli/system-defaults.json`, `/etc/gemini-cli/system-defaults.json`), cozzle leaves it in effect and the tab uses notifications as before.
- **Qwen Code**: `QWEN_CODE_SYSTEM_DEFAULTS_PATH`, the same way, with `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `Notification`, `Stop`, `StopFailure`, `SessionStart` and `SessionEnd`. Context left comes from `context_usage` in `Stop`; Qwen Code does not put the model there. A `PermissionRequest` hook (timeout 960 seconds) gets the requests Qwen Code would ask you about; cozzle shows the card and prints `{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}` (or `"deny"`). Qwen Code then shows no prompt of its own. A one-shot run (`qwen -p`, or with piped input) gets no card: nobody waits there, so Qwen Code declines the call and goes on. Questions (`ask_user_question`) are left to the terminal.
- **GitHub Copilot CLI**: `--plugin-dir` with a cozzle plugin whose `hooks.json` covers `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `Notification` (`permission_prompt`, `elicitation_dialog`), `Stop`, `SessionStart` and `SessionEnd`, only for an interactive start and only on macOS and Linux (the hooks are shell commands). Model and context are only offered to a status line command in your own settings, so cozzle shows none. A `PermissionRequest` hook (timeout 960 seconds) gets each request before Copilot's own rules and prompt; cozzle shows the card and prints `{"behavior":"allow"}` (or `"deny"`, together with the same answer in the `hookSpecificOutput` form). The hook runs before Copilot's rules, so cozzle doesn't ask when you start Copilot with one of these flags: `--allow-all`, `--yolo`, `--allow-all-tools`, `--allow-tool`, `--allow-all-paths`, `--allow-url`, `--allow-all-urls`. cozzle can't see approvals you give inside a session, such as **approve for session** or `/allow-all`. The card can still ask for those calls. **Go to Terminal** hands them back to Copilot. Requests to leave the sandbox (`requestSandboxBypass`), which a hook cannot approve, and questions (`ask_user`) stay in the terminal.
- **OpenCode 1.x**: `OPENCODE_CONFIG_DIR` names a cozzle folder whose `plugins/cozzle.js` forwards `session.status`, `session.idle`, `permission.asked`/`replied`, `question.asked`/`replied`/`rejected` and finished replies of the top-level session (subagent sessions are skipped). The context window comes from the provider list OpenCode reports. For `permission.asked` the plugin waits for the hook's answer and passes it to the reply call of the SDK client OpenCode gives plugins (`postSessionIdPermissionsPermissionId`, `once` or `reject`). OpenCode keeps its own prompt up meanwhile; when you answer there, the plugin stops the hook and the card goes. An OpenCode whose plugin client lacks that call gets no card and asks in the terminal. Questions (`question.asked`) stay in the terminal.
- **OpenCode 2.x** does not run plugins written for 1.x, and there `OPENCODE_CONFIG_DIR` replaces your own global config folder. cozzle runs `opencode --version` at each start (up to 3 seconds) and hands the folder only to 1.x; 2.x, or a version cozzle cannot read, gets no folder and no cards.
- **Codex**: Codex has a `PermissionRequest` hook that can answer, but it runs only hooks you have reviewed and trusted in its `/hooks` view (or managed hooks); cozzle would have to add itself to your trusted list. Requests stay in the terminal.
- **Aider**: no hooks. cozzle sets `AIDER_NOTIFICATIONS=true` and a `AIDER_NOTIFICATIONS_COMMAND` that rings the terminal bell, which Aider runs whenever it waits for you (a finished reply or a yes/no question).
- **Cursor CLI, Kiro CLI, Amp, Goose, Crush**: they read hooks or plugins only from your user folder or the repository (`~/.cursor/hooks.json`, `~/.kiro/hooks/`, `~/.config/amp/plugins/` and `.amp/plugins/`, `~/.agents/plugins/<name>/hooks/hooks.json` for Goose, `crushrc` and `crush.json`), with no launch flag or variable for an extra file (the variables that exist, such as `CRUSH_GLOBAL_CONFIG`, `AMP_SETTINGS_FILE` and `KIRO_HOME`, replace your own configuration instead of adding to it), so cozzle would have to write into your configuration. They stay on the output and notification estimate, and their requests stay in the terminal, even where a hook or plugin could answer (Amp's `tool.call`, Cursor's `beforeShellExecution`).
- A turn stopped with `Esc` may send no end event. When a hooked agent other than Claude Code still reads **Working** but its terminal has been quiet for 20 seconds, the tab goes idle; these agents animate while they work.

## Other terminal agents

cozzle also recognizes these agents when you run them in a cozzle terminal. You install and sign in to them yourself.[^agent-cli]

Every agent below gets:

- **Tab**: its name and icon on the tab, and **Working** while it writes output (see [See agent status in the sidebar](#see-agent-status-in-the-sidebar)).
- **Needs Input** when the agent itself asks for you: its cozzle hooks (see [Agent support levels](#agent-support-levels)), a terminal notification (OSC 9 or OSC 777) or the terminal bell. The tab keeps it until you type in that tab. A notification goes to the list and, for tabs you are not looking at, to the system. Without such a signal cozzle shows nothing rather than guess; it never marks these agents **Done** from quiet output.
- **Prevent sleep while working** while it shows **Working**.

| Agent | Command | Attention signal | cozzle note | Skip permission prompts | Restored with |
|---|---|---|---|---|---|
| Gemini CLI | `gemini` | cozzle hooks ([support levels](#agent-support-levels)) | **Settings → Agent → Gemini CLI extension** | `--approval-mode=yolo` | `gemini --resume <session ID>` |
| GitHub Copilot CLI | `copilot` | cozzle hooks | cozzle skill in cozzle's plugin | `--allow-all` | `copilot --resume=<session ID>` |
| Qwen Code | `qwen` | cozzle hooks | `--append-system-prompt <short note>`, cozzle skill | `--approval-mode=yolo` | `qwen --resume <session ID>` |
| Goose | `goose` | Bell (cozzle sets `GOOSE_CLI_BELL=true`) | `GOOSE_MOIM_MESSAGE_FILE=<short note file>` | — (autonomous by default) | `goose session -r` |
| Amp | `amp` | Bell (cozzle sets `AMP_FORCE_BEL=1`) | — | — (no prompts by default) | `amp threads continue --last` |
| Cursor CLI | `cursor-agent` | Notifications after you turn on `notifications` in `~/.cursor/cli-config.json` | — | `--force` | `cursor-agent resume` |
| Kiro CLI | `kiro-cli` | Notifications after you set `chat.enableNotifications` (`bel` or `osc9`) | — | — | `kiro-cli chat --resume` |
| Aider | `aider` | Bell (cozzle sets `AIDER_NOTIFICATIONS` and a bell command) | — | `--yes-always` | `aider --restore-chat-history` |
| Crush | `crush` | Output only, unless you set `option notifications osc` or `bell` | — | `--yolo` | `crush --continue` |
| OpenCode | `opencode` | cozzle plugin (1.x) | — | `--auto` | `opencode --session <session ID>` |

- **Command**: cozzle recognizes the program by this name, or by the script an interpreter (`node`, `python`, a shell) runs, so npm installs count too. The same word in another command's arguments does not. Cursor's shorter `agent` command is too common a name to recognize.
- **cozzle note** and **Skip permission prompts**: in zsh and bash, cozzle wraps every agent command in a shell function like `claude` (in sh, all but the names with a hyphen), so it can add what this table lists and keep a policy that [requires containers](For-Organizations.md). It adds the flag only to an interactive start (no subcommand or prompt first) that does not choose a permission mode itself. A variable you already set wins. `command <name>` runs the original.
- **Gemini CLI extension**: Gemini CLI reads only a system prompt that replaces its own, or files in its user folder, so cozzle does not pass anything at launch. **Install** writes `~/.gemini/extensions/cozzle/` (`gemini-extension.json`, `GEMINI.md` with the short note that applies only when `COZZLE_ADDR` is set, the cozzle skill in `skills/cozzle/SKILL.md`, on macOS and Linux the state hooks in `hooks/hooks.json`, which do nothing outside cozzle and run only `~/.local/share/cozzle/agent-hooks/gemini/cozzle-cli`, a link cozzle renews when Gemini CLI starts in its terminal, and a `.cozzle-managed` mark). **Remove** deletes only those files, and a folder that cozzle did not create is never changed.
- **Restored with**: when cozzle restarts without the terminal host, it types this documented command in the same tab. Gemini CLI, Qwen Code, GitHub Copilot CLI and OpenCode continue the session ID their cozzle hooks reported for that tab; without one (the hooks did not run, or the session ended) they continue the latest session, like `gemini --resume latest`, `qwen --continue`, `copilot --continue` and `opencode --continue`. The other agents continue the latest session for that folder or repository, so two tabs of the same agent in one folder both open the latest one.
- **cozzle skill**: GitHub Copilot CLI loads the cozzle skill from `skills/cozzle/SKILL.md` in the plugin cozzle passes with `--plugin-dir` (macOS and Linux). Qwen Code loads it from `skills/cozzle/SKILL.md` next to cozzle's system defaults file, which names that folder in `skills.directories`. Gemini CLI loads it from the extension you install in Settings. Crush gets no cozzle note: its `CRUSH_SKILLS_DIR` replaces every global skills folder (including `~/.agents/skills` and `~/.claude/skills`) instead of adding one, so it would hide your own skills. Like other skills, only its short description loads until the agent needs it. OpenCode documents no skill folder it reads from `OPENCODE_CONFIG_DIR`, so it gets no cozzle note.
- Not used: hooks and plugins in your own or the repository's configuration folders, and user instruction files (`AGENTS.md` and the like). cozzle's own hook files go to `${XDG_DATA_HOME:-~/.local/share}/cozzle/agent-hooks/<agent>/<version>/` (`current` instead of the version for OpenCode) and are named only for that launch.


## Things to ask an agent

```text
Open localhost:3000 at mobile size and draw a box where the buttons overlap.
```

```text
Start the dev server in a new terminal tab. If it fails, read the log and fix it.
```

```text
Open the place you just changed in an editor tab.
```

[^cli]: [src/bin/cozzle-cli.rs](../../src/bin/cozzle-cli.rs)
[^agent-guide]: [src/agent_guide.md](../../src/agent_guide.md)
[^subagents]: [src/subagents.rs](../../src/subagents.rs), [src/subagent_view.rs](../../src/subagent_view.rs), [src/subagent_panel.rs](../../src/subagent_panel.rs)
[^agent-config]: [src/agent_config.rs](../../src/agent_config.rs)
[^notify]: [src/notify.rs](../../src/notify.rs)
[^usage]: [src/usage.rs](../../src/usage.rs)
[^agent-cli]: [src/agent_cli.rs](../../src/agent_cli.rs), [src/agent_skill.rs](../../src/agent_skill.rs)
[^agent-state]: [src/agent_state.rs](../../src/agent_state.rs), [src/workspace.rs](../../src/workspace.rs), [src/app.rs](../../src/app.rs)
