---
type: Reference
title: "Platform support"
description: "What works on macOS, Linux and Windows, and why the rest is macOS-only."
tags: [platforms, linux, windows, macos]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-12-03T12:00:00Z" }
sources:
  - id: ci
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/ci.yml
    title: ".github/workflows/ci.yml"
  - id: install
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/update/install.rs
    title: "src/update/install.rs"
  - id: vault
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/login_vault.rs
    title: "src/login_vault.rs"
  - id: browser
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/browser.rs
    title: "src/browser.rs"
---

English | [한국어](Platform-Support-ko.md)

This page is for anyone choosing or running cozzle on Linux or Windows, or setting it up for a team on all three. Linux and Windows are first-class: ✓ means the feature works there, the same way or through that system's own equivalent, and each gap has a one-line reason.

cozzle is built and tested on macOS, Linux (x86_64) and Windows (x86_64) on every push to `main`, on every pull request and once a week.[^ci] It is used daily on macOS.

## Support by system

| Feature | macOS | Linux | Windows | How, or why not |
|---|---|---|---|---|
| Terminals, agents, Git, files, editor, search, browser tab, agent browser commands | ✓ | ✓ | ✓ | |
| Managed policy and audit log | ✓ | ✓ | ✓ | Configuration profile, `/etc/cozzle/policy.json` (root-owned), `HKLM\Software\Policies\Buzzle\cozzle` |
| **Update Now** (signed checksum and version check) | ✓ | ✓ | ✓ | Replaces the app, or both binaries.[^install] A folder cozzle cannot write to opens the download instead, and a `.deb` or `.rpm` install runs `apt` or `dnf` in a terminal tab, or opens the release page when cozzle's repository is not set up |
| Saved logins | ✓ | ✓ | ✓ | Keychain on macOS; an encrypted vault elsewhere, because those password stores let any program you run read them. See [Security and privacy](Security-and-Privacy.md#saved-logins-on-linux-and-windows)[^vault] |
| Claude Code background sessions in the sidebar | ✓ | ✓ | ✗ | cozzle can't see on Windows which program is in front of a terminal. See [AI agents](AI-Agents.md#see-background-sessions) |
| Allow agents without permission prompts at once | ✓ | ✓ | partly | On Windows for `cozzle` commands of Claude Code, and for its background subagents when their requests reach cozzle. See [AI agents](AI-Agents.md#skip-cozzles-cards-in-that-mode) |
| Prevent sleep while agents work | ✓ | ✓ | ✓ | `caffeinate`, `systemd-inhibit`, `SetThreadExecutionState` |
| Delete to the Trash | ✓ | ✓ | ✓ | Trash, `gio trash`, Recycle Bin |
| Video player | ✓ | ✓ | ✓ | The system's web view plays the video, so the formats differ. See [Play a video](File-Editor.md#play-a-video). The player was not checked by hand on Linux and Windows |
| Notifications | ✓ | ✓ | ✓ | Notification center, `notify-send`, a system toast |
| Notification click-through and Deny button | ✓ | ✓ | ✓ | Linux uses notification actions. A Windows toast opens a `cozzle:` link that cozzle registers for your user only, which needs no installer. See [Side panels](Side-Panels.md#notifications) |
| Notification sound switch | ✓ | — | — | Not needed: the system's own notification settings decide the sound there |
| Notification grouping | ✓ | — | — | The system arranges notifications there. See [Side panels](Side-Panels.md#notifications) |
| [Computer use](Computer-Use.md) (agents use other apps) | ✓ | ✗ | ✗ | Built on macOS accessibility first. Elsewhere Settings and `cozzle computer` say that it isn't available. Pictures of windows need macOS 14 |
| Permissions page (camera, microphone, disk) | ✓ | — | — | Not needed: only macOS asks per app |
| Terminals survive an app restart | ✓ | ✓ | ✓ | The terminal host holds the shells. On Windows it holds their ConPTYs and listens on an AF_UNIX socket (Windows 10 1803 or later). See [Terminal](Terminal.md#terminals-survive-restarts) |
| Request card before agents use saved logins | ✓ | ✓ | ✓ | Drawn by cozzle above the page; only a mouse click approves |
| Page dialog cards (`alert`, `confirm`, `prompt`, `browser dialog`) | ✓ | ✓ | ✓ | WKWebView's UI delegate, WebKitGTK's `script-dialog` signal, WebView2's `ScriptDialogOpening` with its own dialogs off. On Linux the leave-page question stays the engine's |
| Short notices, update card and tooltips over a web page or video | ✓ | ✓ | partly | On Windows the page hides while a notice is up, and the update card lies at the bottom of the left sidebar. A tooltip can be hidden where it lies over the page |
| Pop-ups over the page, linked to it | ✓ | ✓ | ✓ | macOS (in tabs of both engines) and Linux make the pop-up's page inside the page's own `window.open` call. On Linux a pop-up without a size or place opens as a linked tab, because WebKitGTK doesn't tell it from one. On Windows the page waits until cozzle has made the tab and hands it over as the new window. A web view covers what cozzle draws there, so the page hides while its pop-up shows. See [Browser](Browser.md#pop-ups) |
| Save-password bar | ✓ | ✓ | ✓ | It reads the typed password in a separate script world (a WebKitGTK script world on Linux, a DevTools isolated world on Windows), never in the page world that page scripts and agent `eval` share |
| Design Mode | ✓ | ✓ | ✓ | It runs in the separate script world; in the page world a page could forge its picks |
| `browser screenshot` | ✓ | ✓ | ✓ | WKWebView's and WebKitGTK's snapshot calls, WebView2's DevTools capture. On Linux `--full` joins captures of the visible page |
| Browser extensions | ✓ (15.4+) | ✗ | ✓ | WKWebExtension, WebView2 profile extensions (the **Open** button for a toolbar popup is macOS only: WebView2 has no call to open one). WebKitGTK cannot load browser extensions: its only extensions are native libraries loaded into the page process |
| Passkeys | ✗ (Developer ID builds only) | engine | engine | macOS needs an entitlement Apple grants only with a Developer ID, which the current releases do not have; elsewhere the web view's own support applies |
| Chromium tabs (optional) | Apple silicon | — | — | Verified only there. Elsewhere the setting is hidden and `browser engine` says it is not available |
| Menu bar, About, Dock icon | ✓ | — | — | macOS concepts; the same commands are in the command palette and shortcuts |
| Language order from the system | ✓ | ✓ | ✓ | System list, `LANG` |
| Browser safe rendering | — | ✓ | — | A WebKitGTK workaround. See [Browser](Browser.md#linux-rendering) |

✓ works, ✗ missing, — not needed on that system.

## Requirements

- macOS: 12 or later. Separate browser sessions need macOS 14, and browser extensions macOS 15.4.
- Linux: glibc 2.39 or later and WebKitGTK 4.1. The app links WebKitGTK and does not start without it; the install script checks for it first. The `.deb` is tested on Ubuntu 24.04 and 26.04 and Debian 13, the `.rpm` on Fedora 44 and 45. See [Getting started](Getting-Started.md#install-with-apt-or-dnf-linux).
- Agent integration needs zsh, bash or sh.

[^ci]: [.github/workflows/ci.yml](../../.github/workflows/ci.yml)
[^install]: [src/update/install.rs](../../src/update/install.rs)
[^vault]: [src/login_vault.rs](../../src/login_vault.rs)
