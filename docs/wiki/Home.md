---
type: Guide
title: "Cozzle"
description: "Overview of Cozzle, the Buzzle team's agent development environment, and the table of contents of this wiki."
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

# Cozzle

Cozzle is the Buzzle team's agent development environment (ADE, Agentic Development Environment). It puts terminals, a browser, a Git graph and a file editor in one window. When you start Claude Code or Codex in a Cozzle terminal, the agent can drive the same screen through the `cozzle` command.

- Cozzle is a native app built in Rust with [gpui](https://www.gpui.rs/). Everything runs locally.[^readme]
- The interface is currently in Korean. This wiki gives the Korean label next to the English name, for example **New workspace** (새 워크스페이스), so you can find it on screen.
- The [README](https://github.com/teamBuzzle/cozzle#readme) has an overview in English, 한국어, 日本語, 简体中文, Español, Français, Deutsch and Português (Brasil).

## Install

1. Download `Cozzle-<version>-macos-universal.dmg` from [Releases](https://github.com/teamBuzzle/cozzle/releases/latest).
2. Open the dmg and drag Cozzle to the Applications folder.
3. The first time, open Cozzle from Finder with **right-click → Open**.

If Releases is empty, the first release has not been published yet, so build from source. To build and run Cozzle for the first time, see [Getting started](Getting-Started.md).

## The window

| Area | What it holds |
|---|---|
| Left sidebar | Workspaces (folders), their tabs, and the subagents of each tab. **New tab** (새 탭) and **New workspace** (새 워크스페이스) buttons |
| Center | The tab bar and the current tab. You can split it to show two tabs side by side |
| Right panel | Four icon tabs: Files, Source Control, Search, Agent. The bell button opens notifications and the gear button opens settings |
| Status bar | Model, remaining plan limits and remaining context of Claude Code or Codex running in a Cozzle terminal. On the right, the working folder of the current tab |
| Menu bar (macOS) | Cozzle, File, Edit, View, Go, Window and Help menus[^menubar] |

Drag the edge of a sidebar to resize it. Press `⌘B` or `⌥⌘B` to hide it.

## Contents

**Start**
- [Getting started](Getting-Started.md): install, build, run, session restore

**Screen**
- [Workspaces and tabs](Workspaces-and-Tabs.md): tab types, split view, sidebar size
- [Right panel](Side-Panels.md): Files, Source Control, Search, Agent, Notifications
- [Terminal](Terminal.md): keys, find, terminal settings
- [Browser](Browser.md): address bar, staying signed in, extensions, developer tools
- [Git graph](Git-Graph.md)
- [File editor](File-Editor.md)

**Agents**
- [AI agents](AI-Agents.md): Claude Code and Codex integration, subagents, permissions
- [Cozzle CLI](Cozzle-CLI.md): `cozzle` command reference

**Reference**
- [Keyboard shortcuts](Keyboard-Shortcuts.md)
- [Settings](Settings.md)
- [Security and privacy](Security-and-Privacy.md)
- [FAQ and troubleshooting](FAQ.md)
- [Feedback and issues](Feedback-and-Issues.md)
- [Releases and versioning](Releases-and-Versioning.md): for team members

[^readme]: [README.md](../../README.md)
[^menubar]: [src/menubar.rs](../../src/menubar.rs)
