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

This page is for anyone choosing or running cozzle on Linux or Windows. It lists what works on each system and gives a one-line reason for each feature that is macOS-only.

cozzle is built and tested on macOS, Linux (x86_64) and Windows (x86_64) on every push to `main`, on every pull request and once a week.[^ci] It is used daily on macOS.

## Works everywhere

Terminals, agents and their status, notifications, Git and the Git graph, the file editor and language servers, search, the browser tab and agent browser commands, managed policy and the audit log.

## Differences

| Feature | macOS | Linux | Windows | Why |
|---|---|---|---|---|
| **Update Now** | Replaces the app | Replaces both binaries | Replaces both binaries, or runs winget | Same signed checksum and version check everywhere.[^install] A folder cozzle cannot write to opens the download instead |
| Saved logins | Keychain | Encrypted vault | Encrypted vault | The system password stores there let any program you run read them. See [Security and privacy](Security-and-Privacy.md#saved-logins-on-linux-and-windows)[^vault] |
| Request card before agents use saved logins | Yes | Agents are refused | Agents are refused | The card is drawn by the macOS page dialog code; until it exists elsewhere, refusing is the safe answer |
| Prevent sleep while agents work | `caffeinate` | `systemd-inhibit` | `SetThreadExecutionState` | |
| Delete to the Trash | Trash | `gio trash` | Recycle Bin | |
| Terminals survive an app restart | Yes | Yes | No | The terminal host needs Unix sockets and passing terminals between processes |
| Page dialog cards (`alert`, `confirm`, `prompt`, `browser dialog`) | Yes | Engine default | Engine default | They hook WKWebView's UI delegate; the other engines show their own dialogs |
| Design Mode | Yes | No | No | It runs in a separate script world, which the other web views do not offer |
| `browser screenshot` | Yes | No | No | It uses WKWebView's snapshot call |
| Browser extensions | macOS 15.4+ | No | No | They use WKWebExtension |
| Passkeys | Signed builds | Engine default | Engine default | They need the app's signed entitlement |
| Notification buttons and click-through | Yes | Plain notification | Plain notification | They use the macOS notification center |
| Notification sound switch | Yes | Hidden | Hidden | The system's own notification settings decide there |
| Permissions page (camera, microphone, disk) | Yes | Not needed | Not needed | Only macOS asks per app |
| Menu bar, About, Dock icon | Yes | No | No | macOS concepts |
| Language order from the system | System list | `LANG` | `LANG` | |
| Browser safe rendering | No | Setting | No | A WebKitGTK workaround. See [Browser](Browser.md#linux-rendering) |

## Requirements

- Linux: glibc 2.39 or later and WebKitGTK 4.1. The app links WebKitGTK and does not start without it; the install script checks for it first. See [Getting started](Getting-Started.md).
- Agent integration needs zsh, bash or sh.

[^ci]: [.github/workflows/ci.yml](../../.github/workflows/ci.yml)
[^install]: [src/update/install.rs](../../src/update/install.rs)
[^vault]: [src/login_vault.rs](../../src/login_vault.rs)
