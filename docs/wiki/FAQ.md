---
type: Guide
title: "FAQ and troubleshooting"
description: "Fixes for common cozzle problems, listed by symptom, and the known limitations."
tags: [troubleshooting, faq]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T09:30:00Z" }
sources:
  - id: extensions
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/extensions.rs
    title: "src/extensions.rs"
  - id: close-prs
    resource: https://github.com/teamBuzzle/cozzle/blob/main/CONTRIBUTING.md
    title: "CONTRIBUTING.md"
  - id: usage
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/usage.rs
    title: "src/usage.rs"
  - id: ssh-auth
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/ssh_auth.rs
    title: "src/ssh_auth.rs"
---

English | [한국어](FAQ-ko.md)

# FAQ and troubleshooting

Use this page to look up a problem by its symptom when cozzle does not work as expected. Each entry gives the cause and the fix. If your problem is not here, tell us in an [issue](https://github.com/teamBuzzle/cozzle/issues/new/choose). You can write in any language. See [Feedback and issues](Feedback-and-Issues.md).

## Troubleshooting

### `cozzle: command not found` in a terminal

The `cozzle` command is set up only when `cozzle-cli` is in the same folder as the app binary.

```sh
cargo build --release          # also builds cozzle-cli
ls target/release/cozzle-cli
```

The `cozzle.app` from [Releases](https://github.com/teamBuzzle/cozzle/releases) contains `cozzle-cli`. If you built the app yourself with `cargo bundle`, copy `cozzle-cli` into `cozzle.app/Contents/MacOS/`. The command then works in terminal tabs that you **open afterwards**.

### macOS blocks the app as from an unidentified developer

The release app is not signed with an Apple Developer ID, and on macOS 15 and later right-click → Open no longer gets past the warning. Try to open cozzle once, then go to System Settings → Privacy & Security and click **Open Anyway**. Or run:

```sh
xattr -dr com.apple.quarantine /Applications/cozzle.app
```

The install script (`curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh`) clears the quarantine flag for you, so an app installed with it opens without this step.

### "Works only in a terminal opened in the cozzle app"

You are in a terminal outside cozzle, or in a shell that lost the `COZZLE_ADDR` and `COZZLE_TOKEN` environment variables (`sudo -i`, `env -i`, a remote session and so on). Run the command again in a cozzle terminal tab.

### "this terminal cannot prove which cozzle tab it is"

A `cozzle` command that changes something has to prove which tab it comes from. This terminal does not have the tab's key (`COZZLE_TAB_KEY`), or the tab that got the key is closed. Commands that only read still work.

- **In tmux**: the tab that started the tmux server is closed. Finish your work in tmux, end it with `tmux kill-server` (this ends every session of that server), and start tmux again in a new cozzle terminal tab.
- **Only in an agent**: look for an agent setting that removes environment variables with `TOKEN` or `KEY` in the name, and let `COZZLE_TAB_KEY` and `COZZLE_TOKEN` through. Without `COZZLE_TOKEN` the message is "Works only in a terminal opened in the cozzle app".
- **Otherwise**: run the command again in a new cozzle terminal tab.

### The agent does not know the `cozzle` command

- If the shell is not zsh, bash or sh (fish, nu and so on), the shell functions that add the guide are not defined. Switch shells, or give the agent the output of `cozzle guide` yourself.
- `command claude` runs the original command without the guide.
- Subcommands (`claude mcp …`, `codex login` and so on) never get the guide.

### Claude limits are missing in the status bar

cozzle reads the limits from the Claude Code status line that `cozzle-cli statusline` saves, and keeps the last reported value.[^usage] No limit batteries show (hold the pointer on **Claude** to see why) when no status line with limits was ever saved in the last 7 days:

- You started Claude Code with `command claude` or with your own `--settings`, so cozzle did not set its status line command.
- Claude Code has no plan limits to report: an API key or a cloud provider account, `claude -p`, or a version that does not send `rate_limits`.

The model and context can also come from the session log, so they still appear. See [AI agents](AI-Agents.md#usage-and-context-display).

### Avatar does not update

cozzle keeps downloaded images and remembers a "no image" answer for a day, so a new photo does not show at once. Delete the cache and open the Git graph tab again:

```sh
rm -r ~/.cache/cozzle/avatars-v2
```

### Browser extensions cannot be installed

If Settings → Extensions shows "Extensions aren't available on this OS version", your operating system cannot run extensions. Extensions need macOS 15.4 or later, or Windows; the Linux web view cannot load them. User scripts (`.user.js`) work on every operating system.[^extensions]

### Sign out of all sites in the browser

Go to Settings → Browser → **Advanced** → **Site data**, click **Clear…**, and confirm with **Clear all**. This deletes the cookies and stored data of every site.

### A terminal tab does not close on the first try

A terminal tab with a running program closes only on the second try. To turn this off, go to Settings → Terminal → **Confirm close while running**.

### An editor tab with unsaved changes does not close

cozzle asks first. Choose **Save**, or **Don't Save** to discard the changes. If saving fails, the tab stays open with your text and shows why.

### Checkout fails in the Git graph

Git refuses a checkout that conflicts with uncommitted changes. Its message appears to the right of the search box. Commit the changes, or set them aside with `git stash` in a terminal, and try again.

### cozzle freezes on Windows after a click on Update

This can happen in version 0.33.0 and earlier: to find out how it was installed, cozzle waits for winget, which sometimes doesn't end. Later versions find that out without winget.

1. Quit cozzle. If the window doesn't close, end it in Task Manager.
2. Download `cozzle-v<version>-windows-x86_64.zip` from the [latest release](https://github.com/teamBuzzle/cozzle/releases/latest).
3. Unpack the zip file into a new folder and start the `cozzle.exe` in it. Your settings and tabs stay.

Use a new folder, because Windows doesn't let you replace the old files: cozzle keeps your terminals running in the background with the old `cozzle-cli.exe`, also after you quit. You can delete the old folder after restarting the computer.

### A saved SSH login fails on Windows without showing the server's key

**Test** says "Host key verification failed" or that the server's key isn't accepted yet, and no card with the fingerprint shows, while `ssh` in a Windows terminal connects. This happens in older versions when the path of cozzle's folder has letters other than English ones, for example a Korean user name. Windows' `ssh` can't start cozzle's sign-in helper from such a path.[^ssh-auth]

1. Update cozzle, and click **Test** again.
2. If the card still doesn't show, quit cozzle, unpack the zip file into a folder such as `C:\cozzle`, and start the `cozzle.exe` in it.

`cozzle ssh open --sftp` needs such a folder also after the update. From any other, the `sftp` prompt asks for the fingerprint and the password itself. Use the **SFTP** button in Settings instead.

### macOS asks for permissions or the Keychain again after an update

macOS ties privacy permissions (files and folders, camera, microphone and so on) and Keychain access to the app's code signature. A build without a Developer ID signature (one you compile, or an ad-hoc signed release) looks like a different app after each update, so:

- Permissions you granted may be missing. Turn cozzle on again in System Settings → Privacy & Security.
- The first fill of a saved browser login asks for your login Keychain password. Releases signed with the project's own certificate ask too, although they keep the permissions above ([why](Security-and-Privacy.md#session-cookies-on-macos)). Choose **Always Allow** to stop the question until the next update. A saved SSH login asks too: up to twice the first time you connect, because cozzle also saves the server's key, and once after that. **Test** in Settings signs in up to three times, so it can ask that often.
- A program running in a cozzle terminal asks under the name of the process that holds the shell, the terminal host (`cozzle-cli`), not the program. A terminal host from before the update keeps the old signature, so its permissions can differ from what System Settings shows for the new app. Quit cozzle normally (`⌘Q`), which closes the terminals and ends the host, and open it again to start a new host.

## Known limitations

**Operating systems**
- On Linux and Windows, saved browser logins live in an encrypted vault you unlock with a master password, not in the system password store; see [Security and privacy](Security-and-Privacy.md#saved-logins-on-linux-and-windows).
- On Windows, **Back** on the first page of a browser tab shows a blank page.
- After cozzle restarts, the panels of a folder opened through an SSH alias can still use the open connection of a saved login that you deleted.
- On Windows, the web page or video hides while a short notice or a request card is up. The update card lies at the bottom of the left sidebar, and hides the page only when the sidebar is closed or narrower than at the start. A tooltip can be hidden where it lies over the page.
- On Windows, the area of a browser tab stays white: update cozzle. v0.30.0 had this problem.
- On Linux, the leave-page question (`beforeunload`) is the web view engine's own dialog. `alert`, `confirm` and `prompt` are cozzle cards on every system.
- Browser extensions need macOS 15.4 or later, or Windows. The Linux web view cannot load them.
- The info panel (About cozzle) and the menu bar exist only on macOS.
- Linux and Windows builds are built and tested on every push to `main`, on pull requests and every week, but cozzle is used daily only on macOS. Every difference is in [Platform support](Platform-Support.md).
- On Linux, a browser tab that stays blank or crashes: set Settings → Browser → Advanced → **Safe rendering** to **On** and restart. See [Browser](Browser.md#linux-rendering).

**Screen and tabs**
- Tabs can be dragged only within their workspace.
- Editor tabs cannot be duplicated.
- The file tree shows at most 2,000 rows at a time.
- The browser opens `http` and `https` addresses and local files that you or an agent open. A link that opens a new window opens as a new browser tab (a setting can send it to the default browser). Sign-in pop-ups that report back to the page work on macOS and Linux, but not yet on Windows. See [Browser](Browser.md#pop-ups).

**Git**
- The Git graph shows the latest 1,000 commits and cuts the graph above 8 lanes.
- A commit always stages all changes (`git add --all`). To commit only some changes, use a terminal.
- Avatars are downloaded one author at a time. In a repository with many authors, it takes a while until all appear.

**Editor**
- Files up to 20 MB open for editing, files up to 50 MB open read-only, and bigger files and files that are not UTF-8 do not open.
- An open tab does not reload a file that changed outside cozzle.

**Agents**
- Claude's remaining context is an estimate. The window is taken as 200K, or 1M when the model name contains `[1m]` or the count is over 200K.
- Search shows up to 500 lines, notifications up to 100, and the session list up to 50.
- A Claude Code tab that left no session file, hook record or `--resume` and later resumed an older session from inside Claude Code shows no subagents, because nothing on disk ties that session to the process.

## Other questions

### Where data goes

cozzle has no account, server or telemetry. Every outbound request is listed in [Security and privacy](Security-and-Privacy.md#outbound-network-requests).

### Can I send a pull request?

Yes. Anyone can open a pull request.[^close-prs] For a bigger change, open an [issue](Feedback-and-Issues.md) first to agree on the approach. A team member reviews every outside pull request, and only team members merge.

[^extensions]: [src/extensions.rs](../../src/extensions.rs)
[^close-prs]: [CONTRIBUTING.md](https://github.com/teamBuzzle/cozzle/blob/main/CONTRIBUTING.md): the Pull requests section lists the requirements and the review steps.
[^usage]: [src/usage.rs](../../src/usage.rs)
[^ssh-auth]: [src/ssh_auth.rs](../../src/ssh_auth.rs)
