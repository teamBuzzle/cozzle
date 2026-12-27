---
type: Guide
title: "Getting started"
description: "How to install or build cozzle, open the first workspace, and how session restore works."
tags: [install, setup]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T12:00:00Z" }
sources:
  - id: release
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/release.yml
    title: ".github/workflows/release.yml"
  - id: readme
    resource: https://github.com/teamBuzzle/cozzle/blob/main/README.md
    title: "README.md"
  - id: install
    resource: https://github.com/teamBuzzle/cozzle/blob/main/scripts/install.sh
    title: "scripts/install.sh"
  - id: agent
    resource: https://github.com/teamBuzzle/cozzle/blob/main/docs/AGENT_INSTALL.md
    title: "docs/AGENT_INSTALL.md"
  - id: update
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/update.rs
    title: "src/update.rs"
  - id: session
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/session.rs
    title: "src/session.rs"
---

English | [한국어](Getting-Started-ko.md)

# Getting started

Follow this page to install cozzle, open your first workspace, and start an agent in a terminal.

## 1. Install

### Download from Releases (macOS)

Each release has an app for Apple silicon (`cozzle-v<version>-macos-arm64.zip`), one for Intel (`-macos-x86_64.zip`) and a universal app for both (`-macos-universal.zip` and `-macos-universal.dmg`). `<version>` is the release number, as in `cozzle-v0.29.0-macos-arm64.zip`. cozzle needs macOS 12 or later.[^release]

The recommended way is the install script. It downloads the zip for your Mac's CPU (the universal one when a release has none), checks it against the release's `SHA256SUMS.txt`, puts `cozzle.app` in `/Applications` (or `~/Applications` when you cannot write there) and clears the download quarantine flag, so macOS opens cozzle without a warning:[^install]

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

To put the app somewhere else, set `PREFIX`: the script installs into `$PREFIX/Applications`, for example `PREFIX=$HOME` for `~/Applications`. `DESTDIR` stages the install under another root (see the Linux section below).[^install]

Or with Homebrew:
```sh
brew install --cask teambuzzle/cozzle/cozzle
```

To install from the dmg instead:

1. Download `cozzle-v<version>-macos-universal.dmg` (or the `.zip`) from [Releases](https://github.com/teamBuzzle/cozzle/releases/latest).
2. Open the dmg and drag cozzle to the Applications folder.
3. Open cozzle once. The app is not signed with an Apple Developer ID, so macOS blocks it. On macOS 15 and later, right-click → Open no longer gets past this.
4. Go to System Settings → Privacy & Security and click **Open Anyway**. Or run:

```sh
xattr -dr com.apple.quarantine /Applications/cozzle.app
```

To check the download, compare it with `SHA256SUMS.txt` from the same release:

```sh
shasum -a 256 cozzle-*-macos-universal.dmg
```

The release app includes the `cozzle` command (`cozzle-cli`). [Releases and versioning](Releases-and-Versioning.md) explains how releases are made.

### Download from Releases (Linux)

Releases have `cozzle-v<version>-linux-x86_64.tar.gz` and `cozzle-v<version>-linux-aarch64.tar.gz`. They are built on Ubuntu 24.04, so they need glibc 2.39 or later, and the browser tab needs WebKitGTK 4.1 (`libwebkit2gtk-4.1-0` on Debian and Ubuntu).[^release]

The install script picks the file for your CPU, checks the signature of `SHA256SUMS.txt` (when your `openssl` supports Ed25519, as OpenSSL 3 does) and the file against it, puts `cozzle` and `cozzle-cli` in `~/.local/bin`, and adds a menu entry in `~/.local/share/applications`:[^install]

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

To install somewhere else, set `PREFIX`: the executables go to `$PREFIX/bin` and the menu entry and icon to `$PREFIX/share`. Without `PREFIX`, `XDG_DATA_HOME` still picks the folder for the menu entry. For a staged install, for example when building a package, set `DESTDIR` as well: every file is written under it, while the menu entry still points to `$PREFIX/bin/cozzle`. A staged install on macOS does not write `~/.config/cozzle/install.json`.[^install]

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | PREFIX=/opt/cozzle sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | PREFIX=/usr DESTDIR="$PWD/pkg" sh
```

To update, run the command again or click **Update Now** on the update card. cozzle downloads the new `.tar.gz`, checks it against `SHA256SUMS.txt` and its signature, renames the new `cozzle` and `cozzle-cli` over the old ones in their folder and restarts. If it cannot write to that folder, the button opens the `.tar.gz` instead.[^update]

### Install with apt or dnf (Linux)

Add cozzle's package repository once, and your package manager installs cozzle, the libraries it needs and every later version. It works on the systems in the [table below](#install-a-deb-or-rpm-linux), for x86_64 and aarch64.

1. Add the repository and install cozzle.

   Ubuntu 24.04 or later, Debian 13:

   ```sh
   sudo install -d -m 0755 /etc/apt/keyrings
   curl -fsSL https://teambuzzle.github.io/cozzle-packages/cozzle.asc | sudo tee /etc/apt/keyrings/cozzle.asc > /dev/null
   sudo tee /etc/apt/sources.list.d/cozzle.sources > /dev/null <<'EOF'
   Types: deb
   URIs: https://teambuzzle.github.io/cozzle-packages/apt
   Suites: stable
   Components: main
   Signed-By: /etc/apt/keyrings/cozzle.asc
   EOF
   sudo apt update && sudo apt install cozzle
   ```

   Fedora 44 or later. dnf asks whether to trust cozzle's signing key, for the index and again for the package. Say yes only if it shows the fingerprint below:

   ```sh
   curl -fsSL https://teambuzzle.github.io/cozzle-packages/rpm/cozzle.repo | sudo tee /etc/yum.repos.d/cozzle.repo > /dev/null
   sudo dnf install cozzle
   ```
2. Start cozzle from the app menu, or run `cozzle`.

To update, run `sudo apt update && sudo apt install --only-upgrade cozzle` or `sudo dnf upgrade --refresh cozzle`, then restart cozzle. The update card does the same: click **Update Now**, then **Update in Terminal**, and cozzle runs the command in a terminal tab, where you enter your password.[^update] A new release is in the repository within about an hour.

The repository's index is signed, and so are its `.rpm` files. The `Signed-By` line lets apt use the key for cozzle's repository only. If the signature doesn't match, apt and dnf install nothing from it.

| Signing key | |
|---|---|
| Fingerprint | `8860E4F23953A5690FEEE3F724467D7DF2CC1F4B` |
| Valid until | 2031-12-26 |

To check the key apt uses, run `gpg --show-keys /etc/apt/keyrings/cozzle.asc`. It must show this fingerprint.

To uninstall, run `sudo apt remove cozzle` or `sudo dnf remove cozzle`. To remove the repository too, delete `/etc/apt/sources.list.d/cozzle.sources` and `/etc/apt/keyrings/cozzle.asc`, or `/etc/yum.repos.d/cozzle.repo`.

### Install a .deb or .rpm (Linux)

You can also download the package without adding the repository. Releases have one for each CPU. It puts the same files in `/usr/bin` and the app menu for every user of the computer, and your package manager installs the libraries cozzle needs, WebKitGTK 4.1 included.[^release]

| System | Tested versions | x86_64 | aarch64 |
|---|---|---|---|
| Ubuntu | 24.04, 26.04 | `cozzle_<version>-1_amd64.deb` | `cozzle_<version>-1_arm64.deb` |
| Debian | 13 | `cozzle_<version>-1_amd64.deb` | `cozzle_<version>-1_arm64.deb` |
| Fedora | 44, 45 | `cozzle-<version>-1.x86_64.rpm` | `cozzle-<version>-1.aarch64.rpm` |

Older versions, such as Ubuntu 22.04 and Debian 12, have an older glibc than cozzle needs, so the package manager refuses the package.

1. Download the file for your system from [Releases](https://github.com/teamBuzzle/cozzle/releases/latest).
2. Install it from the folder you downloaded it to:

   ```sh
   sudo apt install ./cozzle_*.deb      # Ubuntu, Debian
   sudo dnf install ./cozzle-*.rpm      # Fedora
   ```
3. Start cozzle from the app menu, or run `cozzle`.

To update, download the newer file, install it the same way and restart cozzle. cozzle never replaces files that belong to a package, so without the repository **Update Now** opens the release page instead.[^update] To uninstall, run `sudo apt remove cozzle` or `sudo dnf remove cozzle`.

The downloaded packages carry no signature of their own. To check one before you install it, see [Verify a download](Enterprise-and-Security-Review.md#verify-a-download).

### Download from Releases (Windows)

Download `cozzle-v<version>-windows-x86_64.zip` (for example `cozzle-v0.29.0-windows-x86_64.zip`) from [Releases](https://github.com/teamBuzzle/cozzle/releases/latest), unzip it anywhere and run `cozzle.exe`. Keep `cozzle-cli.exe` next to it so the `cozzle` command works in cozzle terminals. The binaries are not code-signed, so SmartScreen may warn on first launch: choose **More info → Run anyway**.[^release]

**Update Now** downloads the new zip, checks it against `SHA256SUMS.txt` and its signature, swaps `cozzle.exe` and `cozzle-cli.exe` in their folder and restarts. Windows cannot overwrite a running program, so cozzle renames the old files aside first and deletes them at a later update.[^update]

Every push to `main`, every pull request and a weekly run build and test cozzle on macOS, Linux and Windows. cozzle is used daily on macOS, and some features are macOS-only; see [Platform support](Platform-Support.md).

On Linux the app links WebKitGTK 4.1 for browser tabs and does not start without it. The install script checks for it first and prints the package to install, for example `sudo apt install libwebkit2gtk-4.1-0` on Debian or Ubuntu. If the library is there but a browser tab cannot start, that tab shows **Browser needs WebKitGTK 4.1** with **Retry**, and terminals, files and Git keep working.

### Install with a prompt

If you already use a coding agent such as Claude Code, Codex or Gemini CLI, it can install cozzle for you on macOS, Linux and Windows.

1. Start your agent in a terminal on the computer you want cozzle on.
2. Paste this prompt:

```text
Install cozzle (https://github.com/teamBuzzle/cozzle) on this computer.
Download https://raw.githubusercontent.com/teamBuzzle/cozzle/main/docs/AGENT_INSTALL.md with curl, read all of it, then follow it.
Ask me before anything that needs my password or replaces an installed cozzle.
Answer in my language.
```

3. Answer its questions. Your agent may also ask before it runs a command.

The agent follows the [install steps for agents](../AGENT_INSTALL.md):[^agent]

- It installs the same release files as the sections above and checks them against `SHA256SUMS.txt`. On a mismatch it stops.
- It asks before it replaces an installed cozzle. Your settings and data stay.
- If cozzle is running, it installs nothing and points you to **Update Now**.
- It never turns off Gatekeeper or SmartScreen. cozzle has no Apple Developer ID signature and no Windows code signature, so the notes above apply here too.
- At the end it tells you the version, where cozzle is, how to open it and how to remove it.

### Troubleshoot the install

| What you see | Cause | What to do |
|---|---|---|
| `cozzle install: curl is required` (or `shasum`, `ditto`, `sha256sum`, `tar`) | The script needs that tool and did not find it | Install the tool with your package manager and run the command again |
| `cozzle install: cozzle needs WebKitGTK 4.1. Install it first, …` | Linux: the library for browser tabs is missing, and the app does not start without it | Install the package the message names (`sudo apt install libwebkit2gtk-4.1-0` on Debian or Ubuntu, `sudo dnf install webkit2gtk4.1` on Fedora, `sudo pacman -S webkit2gtk-4.1` on Arch), then run the command again |
| `cozzle install: only x86_64 and aarch64 are supported on Linux` | Releases have no file for this CPU | [Build from source](#build-from-source) |
| `cozzle install: only macOS and Linux are supported (on Windows, download the zip from the releases page)` | The script does not install on this system | On Windows, follow [Download from Releases (Windows)](#download-from-releases-windows) |
| `cozzle install: could not find the latest release` | The script could not reach `api.github.com`, or GitHub refused the request | Check the network or proxy and try again later, or download the file from [Releases](https://github.com/teamBuzzle/cozzle/releases/latest) |
| `cozzle install: signature check failed` or `cozzle install: checksum mismatch` | The download does not match the release's signed `SHA256SUMS.txt`. Nothing was installed | Run the command again. If it fails again, do not install the file; [open an issue](Feedback-and-Issues.md) |
| `No openssl with Ed25519 support; checking the SHA-256 checksum only` | Not an error. The `openssl` on this computer cannot check Ed25519 signatures (the one that comes with macOS cannot), so the script checks only the checksum | Nothing. The install goes on |
| ``version `GLIBC_2.43' not found`` when you start `cozzle` | x86_64 Linux: the builds from v0.24.0 to v0.29.0 need a newer glibc than Ubuntu 24.04 and Debian 13 have, so the app doesn't start there | Install a release after v0.29.0: run the install command again. It doesn't need the app to start |
| The app landed in `~/Applications`, not `/Applications` | macOS: you cannot write to `/Applications`, so the script used your own Applications folder | Nothing, or set `PREFIX` to choose the folder |
| `Add <folder> to your PATH to run cozzle from a terminal` | Linux: `~/.local/bin` is not on your `PATH`. The menu entry works without it | Add the folder to `PATH` in your shell startup file |
| macOS says it cannot verify cozzle or that it is from an unidentified developer | You installed from the dmg or zip. The app has no Apple Developer ID signature | System Settings → Privacy & Security → **Open Anyway**, or run `xattr -dr com.apple.quarantine /Applications/cozzle.app`. The install script clears the flag for you |
| Windows shows a SmartScreen warning | The binaries are not code-signed | **More info → Run anyway** |
| `cozzle: command not found` in a cozzle terminal | `cozzle-cli` is not next to the app binary | See [FAQ](FAQ.md#troubleshooting) |

More fixes are in [FAQ and troubleshooting](FAQ.md).

### Build from source

You need:

- A Rust toolchain. cozzle uses edition 2024, so you need Rust 1.85 or later.
- `git`. The Git graph, the Changes panel, Search and the file list colors all call `git`.
- `curl`. cozzle uses it to download commit author avatars and to check for updates. The app works without it.

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release
```

The build creates two binaries in `target/release/`:[^readme]

| File | Purpose |
|---|---|
| `cozzle` | The app |
| `cozzle-cli` | The `cozzle` command used in cozzle terminals. It must be in the **same folder** as the app binary |

During development, run the app with `cargo run -- <folder>`. `cargo run` rebuilds only the app, so run `cargo build` again after you change the `cozzle` command.

To build a macOS app bundle:

```sh
cargo install cargo-bundle
cargo bundle --release
cp target/release/cozzle-cli target/release/bundle/osx/cozzle.app/Contents/MacOS/
```

Without the last line, the `cozzle` command does not work in that app's terminals.

For day-to-day development on macOS, `scripts/bundle-dev.sh` does all of this in one step:

```sh
scripts/bundle-dev.sh release                # builds, makes target/release/cozzle.app, ad-hoc signs it and opens it
scripts/bundle-dev.sh                        # same for a debug build (target/debug/cozzle.app)
```

- The script assembles the bundle like the release workflow (both binaries, icon, `Info.plist`, localizations) and signs it ad-hoc with `assets/macos/cozzle.entitlements`.
- If you run the bare binary (`cargo run`, `target/*/cozzle`), macOS permission prompts, the Full Disk Access list and file dialogs don't show cozzle's name, icon or your system language. cozzle also sends no system notifications: alerts stay in its own notification list.
- Set `COZZLE_BUNDLE_NO_OPEN=1` to only build the bundle.
- Re-signing changes the ad-hoc signature, so macOS may ask for permissions again after a rebuild.
- An ad-hoc signed bundle sends notifications through the older macOS notification API; turn them on under System Settings → Notifications → cozzle when macOS asks.

Browser tabs use the operating system's web view: WKWebView on macOS, WebView2 on Windows and WebKitGTK on Linux. cozzle is developed and used daily on macOS. Linux and Windows builds are built and tested on every push to `main`. See [FAQ](FAQ.md#known-limitations) for platform differences.

## 2. Run

Open cozzle from the Applications folder. If you built it yourself, pass folders as arguments:

```sh
# One folder
./target/release/cozzle ~/dev/my-app

# Several folders. Each becomes a workspace
./target/release/cozzle ~/dev/my-app ~/dev/my-api
```

- Arguments that do not exist or are not folders are skipped.
- With no folder, cozzle restores the [last session](#session-restore). If there is no last session, it opens the current folder.

## 3. Open your first workspace

1. Click **New workspace** in the left sidebar, or press `⌘N` (`Ctrl+Shift+N` outside macOS).
2. Choose a folder. cozzle creates the workspace and opens a terminal tab in that folder.
3. Run `claude` or `codex` in the terminal. The agent starts with knowledge of the `cozzle` command. See [AI agents](AI-Agents.md).

## Session restore

cozzle saves its state to `~/.config/cozzle/session.json` every 10 seconds and when it quits. When you start it again with no folder, it restores:[^session]

- Workspaces and sub-workspaces and whether they are collapsed, plus the last workspace and tab you viewed
- Tab types, custom names and order
- The working folder of each terminal
- The address of each browser tab (`http` and `https` only)
- The file of each editor tab
- The panes of each workspace: their tabs, directions and sizes
- The width and visibility of both sidebars
- Claude Code and Codex sessions that were running in terminals. cozzle runs `claude --resume <id>` or `codex resume <id>` in the same tab.
- Unsaved editor text, when cozzle quit without asking about it (from the Dock, at log out or shutdown). It comes back in the editor, still unsaved: cozzle does not write it to the file, and warns you if the file changed in the meantime. Several cozzles that quit together all keep their texts, and two texts of one file come back in two tabs. Until you save or discard it, the text stays in `~/.config/cozzle/restore.json`, which only you can read, so it also survives a crash after the restart.

cozzle skips workspaces whose folder was deleted and editor tabs whose file was deleted. Terminals reattach to the terminal host when it still runs them; otherwise cozzle starts a new shell. Shell history is not restored. To learn how browser sign-ins are kept, see [Browser](Browser.md#staying-signed-in).

## Updating cozzle

When a new version is out, the update card shows **Update Now**. The update does not interrupt your work:[^update]

1. Click **Update Now**. cozzle downloads the release for your Mac's architecture (`-macos-arm64.zip` or `-macos-x86_64.zip`, about half the size of the universal zip; releases without them fall back to the universal zip), checks it against `SHA256SUMS.txt` and its signature, and replaces the app in place while you keep working.
2. The card then shows **Update ready · Restart**. Click **Restart** now, or **Apply on Quit** to get the new version the next time you start cozzle.
3. On restart, cozzle opens the new version where you were: everything in [Session restore](#session-restore), plus unsaved editor text, the editor cursor, the right panel and settings tab, and the last 1,000 lines of each terminal, shown dimmed above the new prompt.

Terminals keep running through the restart. Shells, dev servers and Claude Code or Codex sessions stay alive in a terminal host, and the new version reattaches to them. See [Terminal → Terminals survive restarts](Terminal.md#terminals-survive-restarts).

If you turned the terminal host off, cozzle lists the programs that will stop before it restarts. Checked commands, such as `npm run dev`, run again in the same tab, and Claude Code and Codex sessions resume.

A `.deb` or `.rpm` install updates through your package manager. See [Install with apt or dnf (Linux)](#install-with-apt-or-dnf-linux).

A source build (`target/…`) does not update itself. Its card offers **Open Installed App** when cozzle is installed, or **Install**, which runs the install script in a new terminal tab.

On every update card (up to date, new version, installing, ready, the list of programs that will stop, failed, source build), the buttons sit at the bottom right, and the main one, such as **Update Now**, **Restart** or **OK**, is the rightmost.

Next: [Workspaces and tabs](Workspaces-and-Tabs.md)

[^release]: [.github/workflows/release.yml](../../.github/workflows/release.yml)
[^readme]: [README.md](../../README.md)
[^install]: [scripts/install.sh](../../scripts/install.sh)
[^agent]: [docs/AGENT_INSTALL.md](../AGENT_INSTALL.md)
[^session]: [src/session.rs](../../src/session.rs)
[^update]: [src/update.rs](../../src/update.rs)
