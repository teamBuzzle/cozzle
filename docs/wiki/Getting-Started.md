---
type: Guide
title: "Getting started"
description: "How to install or build Cozzle, open the first workspace, and how session restore works."
tags: [install, setup]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T07:30:00Z" }
sources:
  - id: release
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/release.yml
    title: ".github/workflows/release.yml"
  - id: readme
    resource: https://github.com/teamBuzzle/cozzle/blob/main/README.md
    title: "README.md"
  - id: session
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/session.rs
    title: "src/session.rs"
---

English | [한국어](Getting-Started-ko.md)

# Getting started

Follow this page to install Cozzle, open your first workspace, and start an agent in a terminal.

## 1. Install

### Download from Releases (macOS)

If [Releases](https://github.com/teamBuzzle/cozzle/releases) is empty, the first release has not been published yet. In that case, [build from source](#build-from-source).

The release app is a universal app for Apple silicon and Intel. It needs macOS 12 or later.[^release]

1. Download `Cozzle-<version>-macos-universal.dmg` (or the `.zip`) from [Releases](https://github.com/teamBuzzle/cozzle/releases/latest).
2. Open the dmg and drag Cozzle to the Applications folder.
3. The first time, open Cozzle from Finder with **right-click → Open**. The app is not notarized yet, so a normal open shows a warning. You can also run:

```sh
xattr -dr com.apple.quarantine /Applications/Cozzle.app
```

To check the download, compare it with `SHA256SUMS.txt` from the same release:

```sh
shasum -a 256 Cozzle-*-macos-universal.dmg
```

The release app includes the `cozzle` command (`cozzle-cli`). There are no Windows or Linux releases yet, so build from source on those systems. [Releases and versioning](Releases-and-Versioning.md) explains how releases are made.

### Build from source

You need:

- A Rust toolchain. Cozzle uses edition 2024, so you need Rust 1.85 or later.
- `git`. The Git graph, Source Control, Search and the file list colors all call `git`.
- `curl`. Cozzle uses it to download commit author avatars and Claude usage. The app works without it.

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release
```

The build creates two binaries in `target/release/`:[^readme]

| File | Purpose |
|---|---|
| `cozzle` | The app |
| `cozzle-cli` | The `cozzle` command used in Cozzle terminals. It must be in the **same folder** as the app binary |

During development, run the app with `cargo run -- <folder>`. `cargo run` rebuilds only the app, so run `cargo build` again after you change the `cozzle` command.

To build a macOS app bundle:

```sh
cargo install cargo-bundle
cargo bundle --release
cp target/release/cozzle-cli target/release/bundle/osx/Cozzle.app/Contents/MacOS/
```

Without the last line, the `cozzle` command does not work in that app's terminals.

Browser tabs use the operating system's web view: WKWebView on macOS, WebView2 on Windows and WebKitGTK on Linux. Cozzle is developed and used daily on macOS. Windows and Linux builds are not tested regularly yet. See [FAQ](FAQ.md#known-limitations) for platform differences.

## 2. Run

Open Cozzle from the Applications folder. If you built it yourself, pass folders as arguments:

```sh
# One folder
./target/release/cozzle ~/dev/my-app

# Several folders. Each becomes a workspace
./target/release/cozzle ~/dev/my-app ~/dev/my-api
```

- Arguments that do not exist or are not folders are skipped.
- With no folder, Cozzle restores the [last session](#session-restore). If there is no last session, it opens the current folder.

## 3. Open your first workspace

1. Click **New workspace** (새 워크스페이스) in the left sidebar, or press `⌘N` (`Ctrl+Shift+N` outside macOS).
2. Choose a folder. Cozzle creates the workspace and opens a terminal tab in that folder.
3. Run `claude` or `codex` in the terminal. The agent starts with knowledge of the `cozzle` command. See [AI agents](AI-Agents.md).

## Session restore

Cozzle saves its state to `~/.config/cozzle/session.json` every 10 seconds and when it quits. When you start it again with no folder, it restores:[^session]

- Workspaces and whether they are collapsed, plus the last workspace and tab you viewed
- Tab types, custom names and order
- The working folder of each terminal
- The address of each browser tab (`http` and `https` only)
- The file of each editor tab
- The split view: the two tabs, the direction and the ratio
- The width and visibility of both sidebars
- Claude Code and Codex sessions that were running in terminals. Cozzle runs `claude --resume <id>` or `codex resume <id>` in the same tab.

Cozzle skips workspaces whose folder was deleted and editor tabs whose file was deleted. It does not restore terminal screen contents or shell history. To learn how browser sign-ins are kept, see [Browser](Browser.md#staying-signed-in).

Next: [Workspaces and tabs](Workspaces-and-Tabs.md)

[^release]: [.github/workflows/release.yml](../../.github/workflows/release.yml)
[^readme]: [README.md](../../README.md)
[^session]: [src/session.rs](../../src/session.rs)
