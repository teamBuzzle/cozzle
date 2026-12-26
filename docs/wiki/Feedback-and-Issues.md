---
type: Policy
title: "Feedback and issues"
description: "How to report bugs, request features, ask questions and report security problems, and what the issue labels mean."
tags: [issues, contributing]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T07:30:00Z" }
sources:
  - id: close-prs
    resource: https://github.com/teamBuzzle/cozzle/blob/main/CONTRIBUTING.md
    title: "CONTRIBUTING.md"
  - id: templates
    resource: https://github.com/teamBuzzle/cozzle/tree/main/.github/ISSUE_TEMPLATE
    title: ".github/ISSUE_TEMPLATE/"
  - id: menubar
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/menubar.rs
    title: "src/menubar.rs"
  - id: security
    resource: https://github.com/teamBuzzle/cozzle/blob/main/SECURITY.md
    title: "SECURITY.md"
---

English | [한국어](Feedback-and-Issues-ko.md)

# Feedback and issues

This page explains how to send bugs, feature requests and questions to the team. cozzle is built by the Buzzle team. Anyone can also open a pull request; for a bigger change, open an issue first to agree on the approach.[^close-prs] A team member reviews every outside pull request, and only team members merge.

**Open an issue: https://github.com/teamBuzzle/cozzle/issues/new/choose**

The macOS menu bar Help → **Report an Issue…** opens the same page.[^menubar]

Before you post, search the [existing issues](https://github.com/teamBuzzle/cozzle/issues) and the [FAQ](FAQ.md) for the same problem.

## Three forms

### Bug report

Use it when something does not work as expected. It gets the `bug` and `needs-triage` labels automatically.[^templates]

| Field | What to write | Required |
|---|---|---|
| What happened | What you saw. Copy any error message as is | Yes |
| Steps to reproduce | Numbered steps that make it happen again | Yes |
| What you expected | What should have happened | Yes |
| Area | Terminal, Browser, Git graph, File editor, Claude Code / Codex integration, cozzle CLI, Shortcuts, Settings, Session restore, Other | Yes |
| Operating system | macOS, Linux, Windows | Yes |
| Versions | Your OS version and the cozzle version or commit. Example: `macOS 26.1, main@7d3c633` | |
| Screenshots or logs | Screens or logs. **Do not paste secrets such as tokens or passwords** | |

To see the commit you are running, run this in the repository folder:

```sh
git rev-parse --short HEAD
```

### Feature request

Use it for a new feature or a change you want. It gets the `enhancement` and `needs-triage` labels automatically.

| Field | What to write | Required |
|---|---|---|
| Problem | What you are trying to do and what stops you now | Yes |
| Proposal | How you want it to work | Yes |
| Alternatives or workarounds | What you use instead today | |
| Area | The related area | |

### Question

Use it when you want to know how to do something. **You can write in any language.** It gets the `question` label automatically.

| Field | What to write | Required |
|---|---|---|
| Question | What you want to ask | Yes |
| Context | What you are trying to do, your OS, what you already tried | |

Blank issues are turned off. Choose one of the three forms.

## Crash and hang reports

If cozzle crashes (a panic in the app, the `cozzle` command or the terminal host) or its window stops responding for 5 seconds or more, it writes a text report on your computer. On macOS it also writes one when only web pages still take clicks: the rest of the window misses several clicks in a row, stays undrawn after a click, or answers one only after a page lets go of the mouse. Nothing is sent anywhere. At the next launch, Notifications shows **cozzle crashed or froze**; click it to show the newest report in your file manager, then attach the file to a [bug report](https://github.com/teamBuzzle/cozzle/issues/new/choose).

| System | Folder |
|---|---|
| macOS | `~/Library/Logs/cozzle` |
| Linux | `$XDG_STATE_HOME/cozzle/logs` (default `~/.local/state/cozzle/logs`) |
| Windows | `%LOCALAPPDATA%\Cozzle\Logs` |

A report holds the time, cozzle version, operating system, which part failed, and for a crash the thread name, panic message, source location and backtrace; for a hang, how long the window did not respond. A report about clicks also lists the last 16 mouse button events (which button, when, and whether it went down on a page, never where), when the window was last drawn, and which view gets the keys. It does not collect terminal or page contents, but a panic message can quote a value, so read the file before you attach it. The newest 20 reports are kept. Crashes outside cozzle's own code (for example inside a system library) are not caught; use the operating system's crash report for those.

## Unexpected input in a terminal

If letters appear that you did not type, run `cozzle tab input-log <id>` soon after, in another terminal tab. Find the ID with `cozzle tab list`. cozzle asks you on a card first, also when an agent runs the command. Once you allow it, the command prints the path of a file in the folder above.

The file shows the time and size of each input, so it can tell how long a password is that you typed in that tab. If you typed one, look at the file and delete those lines before you attach it to your bug report.

cozzle keeps the last 200 inputs of each tab in memory only, and writes the file only when this command runs. Each line holds the time, the source (key, text, paste, mouse, focus, or the terminal's own reply to a program), the size (text and pastes only roughly, such as `10-99` characters), and whether you or cozzle sent it. On macOS it adds whether the input came with a new key press in this tab, the same one as an earlier line, or none, and for a key press how long before it was, whether it was a repeat, and whether another program made it. It never holds the text or which key it was, and tells nothing about keys pressed in other tabs. When cozzle starts, it removes such files that are more than a day old.

## Korean does not appear in a terminal (macOS)

If Korean vanishes as you type it in a terminal while English letters arrive, attach `input-method.txt` from the folder above to your bug report. cozzle adds a line to that file, at most one of each kind a minute, when:

- several letters in a row don't reach the terminal
- it takes the keyboard back from a web page
- it takes the keyboard back because nothing in the window had it
- the input source changes while you're in a terminal

The line holds the time, what happened, which view gets the keys, and the selected input source. It never holds the letters or any text. `cozzle tab status <id>` shows the same state at that moment.

## Security problems

**Do not report a vulnerability in a public issue.**[^security] Report it through a [private security advisory](https://github.com/teamBuzzle/cozzle/security/advisories/new).

- Describe what you found, how to reproduce it, and the version or commit you tested.
- You can write in any language.
- Only the latest `main` is supported.

## Labels

| Label | Meaning |
|---|---|
| `bug` | Bug report |
| `enhancement` | Feature request |
| `question` | Question |
| `needs-triage` | The team has not looked at it yet |
| `needs-info` | More information is needed. Please answer the questions |
| `confirmed` | The team reproduced it or decided to do it |
| `in-progress` | Being worked on |
| `duplicate` | Same as an existing issue. The discussion continues there |
| `wontfix` | Not planned this time |
| `platform: macOS` · `platform: Linux` · `platform: Windows` | Happens only on that operating system |

[^close-prs]: [CONTRIBUTING.md](https://github.com/teamBuzzle/cozzle/blob/main/CONTRIBUTING.md): the Pull requests section lists the requirements and the review steps.
[^templates]: [.github/ISSUE_TEMPLATE/](../../.github/ISSUE_TEMPLATE/)
[^menubar]: [src/menubar.rs](../../src/menubar.rs)
[^security]: [SECURITY.md](../../SECURITY.md)
