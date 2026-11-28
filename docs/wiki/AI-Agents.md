---
type: Guide
title: "AI agents"
description: "How Cozzle works with Claude Code and Codex: the added guide, subagents, permissions, keeping awake and the usage display."
tags: [agents, claude-code, codex]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T09:30:00Z" }
sources:
  - id: cli
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/bin/cozzle-cli.rs
    title: "src/bin/cozzle-cli.rs"
  - id: agent-guide
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_guide.md
    title: "src/agent_guide.md"
  - id: subagents
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/subagents.rs
    title: "src/subagents.rs, src/subagent_view.rs"
  - id: agent-config
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_config.rs
    title: "src/agent_config.rs"
  - id: notify
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/notify.rs
    title: "src/notify.rs"
  - id: usage
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/usage.rs
    title: "src/usage.rs"
---

English | [한국어](AI-Agents-ko.md)

# AI agents

This page is for people who use Claude Code or Codex in Cozzle terminals. It covers how to start an agent, what Cozzle adds to it, how to watch subagents, and the permission and usage displays.

When you start Claude Code or Codex in a Cozzle terminal, Cozzle tells the agent how to use Cozzle. The agent then uses the [`cozzle` command](Cozzle-CLI.md) to drive the browser tab you are looking at, read other terminals' logs, and open files in editor tabs to show you.

Install Claude Code and Codex and sign in to them yourself. Cozzle only starts them.

## Start an agent

Run it in a Cozzle terminal as usual:

```sh
claude
claude "Find what's broken on the login screen"
codex
```

## What Cozzle adds

Cozzle terminals (when the shell is zsh, bash or sh) define `claude` and `codex` shell functions. Only when they start an interactive session, they put the arguments below in front, and keep your own arguments after them.[^cli]

| Tool | Added arguments | When |
|---|---|---|
| Claude Code | `--append-system-prompt <Cozzle guide>` | Always |
| Claude Code | `--permission-mode bypassPermissions` | [Skip permission prompts](#skip-permission-prompts) is on, and you did not pass `--permission-mode` or `--dangerously-skip-permissions` yourself |
| Codex | `-c developer_instructions=<Cozzle guide>` | Always |
| Codex | `--dangerously-bypass-approvals-and-sandbox` | Skip permission prompts is on, and you did not pass that option or `--yolo` yourself |

Subcommands such as `claude mcp list`, `claude update`, `codex login`, `--version` and `--help` get nothing. To run the original command without the guide, use `command claude` or `command codex`.

The Cozzle guide is the same as [`src/agent_guide.md`](https://github.com/teamBuzzle/cozzle/blob/main/src/agent_guide.md) in the repository. Print it in a terminal with `cozzle guide`. Its main rules:[^agent-guide]

- Check web pages in the Cozzle browser tab instead of starting a separate browser.
- Do not keep adding tabs. Reuse a tab for the same purpose with the same `--name`.
- Show what the user needs to see now in the next pane with `--split`. For things the user does not need to watch, such as logs and builds, only create the tab.
- Start dev servers and builds in their own terminal with `cozzle tab new terminal --name <name> --run <command>`, and read the log with `tab read`.
- To point at a problem, draw a box and a label on the page and send `cozzle notify`.
- Show file locations by opening them with `cozzle open <file> --line N` instead of writing the path.
- When a page needs a sign-in, do not ask for the password. Ask the user to sign in in the Cozzle browser.
- Do not close the browser tab the user is looking at or move it to another address.

## Subagents

Subagents that Claude Code starts with its Agent (Task) tool appear in the left sidebar, below the terminal tab that started them.[^subagents]

- Each row shows the name (the Agent tool's `description`), the state and the elapsed time. The state is running (실행 중), done (완료) or stopped (멈춤). A subagent counts as stopped when its log has not changed for more than 10 minutes without a finish mark.
- Click the list header to collapse or expand the list. The header shows the count and how many are running.
- Click a row to open a subagent view tab. It shows the request, tool calls, results and the last answer, in order.
- The list and the view reload every 3 seconds.
- The view tab only reads log files. Closing it does not stop the subagent.

Cozzle reads the logs under `<config folder>/projects/<folder>/<session>/subagents/`. The config folder is `CLAUDE_CONFIG_DIR`, or `~/.claude` when it is not set. Codex logs do not record subagents separately, so only Claude Code subagents appear.

Agents read the same list with `cozzle agents`.

## View the agent configuration

The **Configuration** (구성) tab of the [Agent section](Side-Panels.md#agent) in the right panel shows the instructions (`CLAUDE.md`, `AGENTS.md`), a settings summary, skills, commands, rules, MCP servers and plugins that apply to the workspace. Agents read the same list with `cozzle agent config` and open this tab for you with `cozzle panel agent`.[^agent-config]

## Skip permission prompts

[Settings](Settings.md#agent) → Agent → **Skip permission prompts** (권한 확인 없이 실행). It is **on** by default.

When it is on, the agent does not ask before each file change or command. For Codex, it also turns off the sandbox. Turn it off if you want to approve each action. The change applies to Claude Code and Codex sessions that you **start afterwards**. Options that you pass yourself always win. A workspace settings file can only turn this setting off.

## Prevent sleep while working

[Settings](Settings.md#agent) → Agent → **Prevent sleep while working** (작업 중 잠자기 막기). It is on by default.

While Claude Code or Codex runs in a Cozzle terminal, the screen does not turn off and the computer does not sleep. This ends when all agents finish or Cozzle quits.

| Operating system | Method |
|---|---|
| macOS | `caffeinate -dims` |
| Linux | `systemd-inhibit --what=idle:sleep` |
| Windows | Not supported yet |

## Get notified when work is done

When an agent runs `cozzle notify "title" "body"`, the notification goes to the Cozzle list and also appears as an operating system notification. The agent guide tells agents to use it only for finished work and requests for confirmation, not for every progress step. To turn it off, see [Notifications](Side-Panels.md#notifications).[^notify]

## Usage and context display

The status bar shows this only while an agent runs in a Cozzle terminal. It refreshes every 15 seconds.[^usage]

```
● Claude  opus-5-5 · 5시간 77% 남음 · 주간 93% 남음 · 컨텍스트 50% 남음
```

(5-hour limit 77% left, weekly 93% left, context 50% left.)

| Item | Source |
|---|---|
| Model | The Claude Code status line (see below). If it is missing or older than the log, the latest session log in that terminal's working folder |
| Remaining context | The Claude Code status line. Otherwise, the token count of the last response in the same log. For Claude, the window is taken as 200K, or 1M when the model name contains `[1m]` or the count is over 200K (an estimate) |
| Claude 5-hour and weekly limits | The newest Claude Code status line saved in the last hour, from any session. Without one, the field stays empty |
| Codex limits | The values in the Codex session log |

For Claude Code, Cozzle starts `claude` with `--settings` that sets its status line command to `cozzle-cli statusline`. That command saves the status line JSON of each session to `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/`, then runs your own status line command, if you set one, and shows its output. Cozzle reads no sign-in token and sends no request for usage.[^cli]

When the same tool runs in several terminals, the tab you are viewing comes first. What the status line files hold and which status line command runs is in [Security and privacy](Security-and-Privacy.md#how-cozzle-gets-claude-usage).

## Continue a session

- **When Cozzle restarts**: Cozzle saves the session IDs that were running in terminals and continues them in the same tab with `claude --resume <id>` or `codex resume <id>`. See [Session restore](Getting-Started.md#session-restore).
- **To pick an earlier session**: in the [Sessions tab](Side-Panels.md#sessions) of the Agent section, right-click → **Resume this session** (이 세션 이어서 열기).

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
[^subagents]: [src/subagents.rs](../../src/subagents.rs), [src/subagent_view.rs](../../src/subagent_view.rs)
[^agent-config]: [src/agent_config.rs](../../src/agent_config.rs)
[^notify]: [src/notify.rs](../../src/notify.rs)
[^usage]: [src/usage.rs](../../src/usage.rs)
