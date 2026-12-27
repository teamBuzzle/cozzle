---
type: Guide
title: "cozzle"
description: "Overview of cozzle, the ADE for web developers, and the table of contents of this wiki."
tags: [overview]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T07:30:00Z" }
sources:
  - id: readme
    resource: https://github.com/teamBuzzle/cozzle/blob/main/README.md
    title: "README.md"
  - id: menubar
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/menubar.rs
    title: "src/menubar.rs"
---

English | [한국어](Home-ko.md)

# cozzle

**The ADE for web developers**

Your terminal, browser and Git are in one window. Your agent uses the same browser you see, even on sites you're signed in to, and it never sees your passwords.

ADE stands for Agentic Development Environment. Start Claude Code or Codex in a cozzle terminal, and the agent drives the same screen through the `cozzle` command. It writes the code and checks the page in the browser tab you see. If something's off, it fixes it. cozzle also has a Git graph and a file editor.

- cozzle is a native app built in Rust with [gpui](https://www.gpui.rs/). Everything runs locally.[^readme]
- The interface is available in eight languages; this wiki uses the English labels. Change the language in [Settings](Settings.md#general) → General → **Language**.
- The [README](https://github.com/teamBuzzle/cozzle#readme) has an overview in English, 한국어, 日本語, 简体中文, Español, Français, Deutsch and Português (Brasil).

## Install

Run this in a terminal (recommended). It installs the latest release in `/Applications` and macOS opens it without a warning:

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

Or use the dmg:

1. Download `cozzle-v<version>-macos-universal.dmg` (for example `cozzle-v0.29.0-macos-universal.dmg`) from [Releases](https://github.com/teamBuzzle/cozzle/releases/latest).
2. Open the dmg and drag cozzle to the Applications folder.
3. Open cozzle once. macOS blocks it, because the app is not signed with an Apple Developer ID.
4. Go to System Settings → Privacy & Security and click **Open Anyway**, or run `xattr -dr com.apple.quarantine /Applications/cozzle.app`.

To build cozzle from source or run it for the first time, see [Getting started](Getting-Started.md).

## The window

| Area | What it holds |
|---|---|
| Left sidebar | Workspaces (folders), their tabs, and the subagents of each tab. **New tab** and **New workspace** buttons |
| Center | The tab bar and the current tab. You can split it into panes to show several tabs at once |
| Right panel | Four icons: Files, Changes, Search, Agent. **⋯** opens Problems and Debug. The bell button opens notifications and the gear button opens settings |
| Status bar | Model, remaining plan limits and remaining context of Claude Code or Codex running in a cozzle terminal. On the right, the working folder of the current tab |
| Menu bar (macOS) | cozzle, File, Edit, View, Go, Window and Help menus[^menubar] |

Drag the edge of a sidebar to resize it. Press `⌘B` or `⌥⌘B` to hide it.

## Contents

**Start**
- [Getting started](Getting-Started.md): install, build, run, session restore

**Screen**
- [Workspaces and tabs](Workspaces-and-Tabs.md): tab types, split view, sidebar size
- [Right panel](Side-Panels.md): Files, Changes, Search, Agent, Notifications
- [Terminal](Terminal.md): keys, find, terminal settings
- [Browser](Browser.md): address bar, staying signed in, extensions, developer tools
- [Git graph](Git-Graph.md)
- [Pull requests and issues (GitHub, GitLab, Gitea)](GitHub.md)
- [File editor](File-Editor.md)

**Agents**
- [AI agents](AI-Agents.md): Claude Code and Codex integration, subagents, permissions
- [Agents in containers](Agent-Containers.md): run an agent in docker or podman that sees only the workspace
- [Computer use](Computer-Use.md): let agents look at and use other apps, off by default
- [cozzle CLI](Cozzle-CLI.md): `cozzle` command reference

**Reference**
- [Keyboard shortcuts](Keyboard-Shortcuts.md)
- [Settings](Settings.md)
- [Security and privacy](Security-and-Privacy.md)
- [Reliability and supply chain](Reliability-and-Supply-Chain.md): CI, dependency and release checks
- [Enterprise and security review](Enterprise-and-Security-Review.md): one page for a company security questionnaire
- [For organizations](For-Organizations.md): managed policy, audit log, proxy
- [Platform support](Platform-Support.md)
- [FAQ and troubleshooting](FAQ.md)
- [Feedback and issues](Feedback-and-Issues.md)
- [Releases and versioning](Releases-and-Versioning.md): for team members

[^readme]: [README.md](../../README.md)
[^menubar]: [src/menubar.rs](../../src/menubar.rs)
