---
type: Reference
title: "Settings"
description: "Every cozzle setting with its default value, the settings file and the other files cozzle uses."
tags: [settings]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T09:30:00Z" }
sources:
  - id: app
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/app.rs
    title: "src/app.rs"
  - id: settings_view
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/settings_view.rs
    title: "src/settings_view.rs"
  - id: settings
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/settings.rs
    title: "src/settings.rs"
  - id: extensions
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/extensions.rs
    title: "src/extensions.rs"
  - id: update
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/update.rs
    title: "src/update.rs"
  - id: lsp
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/lsp/servers.rs
    title: "src/lsp/servers.rs"
  - id: ssh-kind
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/ssh_kind.rs
    title: "src/ssh_kind.rs"
---

English | [한국어](Settings-ko.md)

# Settings

This reference lists every cozzle setting, its default value, and the settings file.

Open Settings with the gear button at the top of the right panel, or press `⌘,` (`Ctrl+Shift+,` outside macOS). The categories are on the left: **General**, **Agent**, **Terminal**, **Browser**, **Language Servers**, **Extensions**, **Shortcuts** and **Permissions**. In a narrow right panel the list shows only icons; point at one to see its name. Changes are saved at once.[^app] Shortcuts, extensions and language server settings apply to all projects. **Permissions** also has [Computer use](Computer-Use.md). The system keeps that value, so it isn't in `settings.json`, and no command can change it.

- **Search settings** at the top lists matching settings from every category. It matches the name and the `settings.json` key, such as `terminalFontSize`. Press `⌘F` while Settings has focus to jump to it.
- Settings you rarely change are under **Advanced** at the end of a category. Click it to show them.
- Point at the ⓘ icon next to a name for a longer explanation.
- `Tab` and `Shift+Tab` move between controls. `Space` or `Enter` presses the focused one; on a pop-up button it opens the menu.

## Your settings and project overrides

A setting can be saved for all projects or only for the open project. The value in effect is your organization's policy first, then the project's value, then your value for all projects, then the default.[^settings]

| Who sets it | File | Applies to |
|---|---|---|
| Your organization | Managed policy | Every project. See [For organizations](For-Organizations.md) |
| The project | `<project folder>/.cozzle/settings.json` | Only the project (workspace) open now, and only the keys in the file |
| You | `~/.config/cozzle/settings.json` | Every project, for each setting the project does not override |

- Each row shows the value in effect.
- With a project open, the top of Settings shows **Save for all | Save to project**. It starts on **Save for all**, and you can switch it for each open project. Point at **Save to project** to see the file it writes.
- While **Save to project** is on, a change to a setting the project file can hold goes to `.cozzle/settings.json`. A setting it cannot hold still saves for all projects, and its row says **All projects only**.
- A row whose value comes from the project file shows a folder icon with the project's name and **Revert**. **Revert** (**Use the value for all projects**) removes the key from the project file. Changing that row with **Save for all** on saves your value for all projects, and the row says **Project value still applies** because the project's value still wins.
- cozzle creates `.cozzle/settings.json` with the project's first value and shows **Created .cozzle/settings.json** with **Show**, which opens the file in an editor tab. cozzle does not add the file to `.gitignore`, so your team can share it.
- Open terminals and browser tabs use the values of their own project. When a file changes outside cozzle, cozzle reads it again within a few seconds.
- Both files accept `//` and `/* */` comments and trailing commas.

A project file comes with the repository, so someone else can write it. cozzle limits what it accepts:

| Kind | Settings |
|---|---|
| Any value | Terminal font, size, weight, line height, color theme, cursor shape, cursor blink, copy on select, bell, scroll speed, new tab folder, scrollback; browser search engine, new tab viewport size, zoom; usage gauge; commit info for the cursor line; problems at the end of the line |
| Managed by your organization | A row your organization's policy fixes shows the enforced value, cannot be changed, and says **Managed by your organization**. The policy wins over both files. See [For organizations](For-Organizations.md) |
| Safer value only | Run without permission prompts and Allow agents without permission prompts at once can only be turned off. Confirm multi-line paste, confirm close while running and ask before agents use saved logins can only be turned on. Changing them the other way with **Save to project** on saves for all projects, removes the project value, and shows **Saved for all projects** |
| All projects only | Language, shell and shell arguments, new tab start page, new-window links, safe rendering, prevent sleep while working, container image and container network, system notifications and their kinds, sound and grouping, check for updates automatically and its time, shortcuts, extensions |

- Keys that are not accepted are ignored, and a notification tells you. A file that cannot be read is ignored as a whole, and Settings does not overwrite it.
- cozzle neither reads nor writes the `.cozzle` folder or the settings file if it is a symbolic link.

Agents read and change settings with `cozzle settings`. A change that weakens a safeguard or decides what runs waits for your answer on the request card, and every change by an agent appears in the notifications. See [cozzle CLI](Cozzle-CLI.md#change-settings).

## General

| Setting | Default | Description |
|---|---|---|
| Language | Use System Setting | The language of the cozzle window and menu bar: Use System Setting, 한국어, English, 日本語, 简体中文, Español, Português (Brasil), Deutsch or Français. Use System Setting picks the first of these in the macOS language order (System Settings > General > Language & Region), or English if none match. The change applies at once, without a restart. In other languages the title also contains "Language" (for example "Sprache / Language"), so you can find the row in any language. All projects only |
| Usage gauge | Remaining | What the usage batteries in the status bar show: **Remaining** fills by the part left, **Used** fills by the part used. The tooltip says which one is shown. See [AI agents](AI-Agents.md#usage-and-context-display) |
| Check for updates automatically | On | Checks GitHub Releases for a new version 10 seconds after launch and every 6 hours (ⓘ). **Check for Updates…** in the menu works even when this is off. See [Security and privacy](Security-and-Privacy.md#outbound-network-requests)[^update] |
| Time of the automatic check | Any time | Pick an hour (00:00 to 23:00) and cozzle checks once a day in that hour, while it is open, instead of at launch and every 6 hours. `updateHour` in the settings file (`0` to `23`). An organization can fix the hour; see [For organizations](For-Organizations.md) |
| Show commit info for the cursor line | On | In the **Editor** group. Shows the author, age and summary of the commit for the cursor line after the line in editor tabs. See [File editor](File-Editor.md#commit-info-for-the-cursor-line) |
| Show problems at the end of the line | On | In the **Editor** group. Shows the first line of each line's most severe problem after the line. See [File editor](File-Editor.md#problems) |
| Format on save | On | In the **Editor** group. In trusted folders, when the project has a formatter config (or for Go files), saving first formats the file with that formatter, then saves. Without one it saves as written. See [File Editor](File-Editor.md#save). Only the user settings file sets it |
| Vim keys | Off | In the **Editor** group. Vim keys in file editor tabs; the status bar shows the mode. See [File editor](File-Editor.md#vim-keys) |
| Agent when none is running | Claude Code | In the **Editor** group. Which agent answers **Fix with Agent** and **Ask Agent** when no session runs in the workspace: Claude Code, Codex, or **Ask Each Time**. Falls back to whichever is installed. All projects only. See [File editor](File-Editor.md#fix-with-agent-and-ask-agent) |
| Checkpoints kept | 50 | File only, no row in Settings: key `checkpointLimit` (1–1000). Agent turn [checkpoints](Side-Panels.md#checkpoints) kept per workspace; older ones are removed. All projects only |
| Agent time limit | 180 | File only, no row in Settings: key `editorAgentTimeout`, in seconds (30–1800). A one-shot **Fix with Agent** or **Ask Agent** run that takes longer is stopped. All projects only |
| System notifications | On | In the **Notifications** group. Also shows notifications in the operating system's notification center. Check it with **Send** on the **Test notification** row below. See [Notifications](Side-Panels.md#notifications) |
| Needs input | On | In the **Notifications** group. A system notification when an agent asks for permission or waits for your answer. Key `notifyNeedsInput` |
| Turn done | On | A system notification when an agent finishes its turn. Key `notifyTurnDone` |
| Failures | On | A system notification when something fails, such as a Git action or saving a file. Key `notifyFailed` |
| Sound | On | Plays the notification sound with system notifications. Shown only on macOS; elsewhere the system's own notification settings decide. Key `notificationSound` |
| Grouping | Per workspace | How Notification Center groups cozzle's notifications: Per workspace, Per tab, One group. Applies to new notifications. Shown only on macOS. Key `notificationGrouping` (`workspace`, `tab`, `app`). See [Notifications](Side-Panels.md#notifications) |

## Agent

| Setting | Default | Description |
|---|---|---|
| Run without permission prompts | Off | Runs Claude Code and Codex typed in cozzle terminals without permission prompts. Applies from the next start, also in open terminals. See [AI agents](AI-Agents.md#skip-permission-prompts) |
| Allow agents without permission prompts at once | On | While an agent runs without permission prompts, cozzle allows its file, Git and pull request requests without a card, and most requests Claude Code itself still raises. Notifications lists them. See [AI agents](AI-Agents.md#skip-cozzles-cards-in-that-mode) |
| Their deletions inside the working folder | Allow more commands | What an agent without permission prompts may delete there without a card: **Always ask**, **Allow plain rm and rmdir** or **Allow more commands**. Files that aren't in Git yet are gone for good. When cozzle sees a deletion elsewhere in a command, it asks. Key `bypassRemovals` (`"ask"`, `"basic"`, `"wider"`). All projects only; a wider step written into the file has no effect until you choose it here or allow `cozzle settings set` on the request card. See [AI agents](AI-Agents.md#removals-in-the-working-folder) |
| Codex skill | — | **Install** or **Update** puts the cozzle guide skill in `~/.codex/skills/cozzle`. Only a folder cozzle created is changed. See [AI agents](AI-Agents.md#what-cozzle-adds) |
| Gemini CLI extension | — | **Install**, **Update** or **Remove** the cozzle note in `~/.gemini/extensions/cozzle`. Only a folder cozzle created is changed. See [AI agents](AI-Agents.md#other-terminal-agents) |
| Agents | — | Each agent cozzle recognizes, what it supports for it (Status, Notifications, Resume, cozzle guide, Skip prompts) and whether it is installed. See [AI agents](AI-Agents.md#other-terminal-agents) |
| Audit log | Off | Writes agent actions on this computer to `~/.config/cozzle/audit.jsonl` (one JSON event per line). Key `auditLog`, file `auditLogPath`. See [For organizations](For-Organizations.md#audit-log) |
| Agent rules | Empty | Rules added to every agent cozzle starts: **All workspaces**, and **This workspace** after them. Agents started next get a change. User file only. Keys `agentRules`, `workspaceAgentRules`. See [AI agents](AI-Agents.md#give-every-agent-your-rules) |
| Prevent sleep while agents work | On | Keeps the screen on and the computer awake while Claude Code or Codex works (not while it waits for you), until 30 seconds after it stops. See [AI agents](AI-Agents.md#prevent-sleep-while-working) |
| Advanced › Containers › Container image | — | The image **New Agent in Container** uses when the repository's `.devcontainer/devcontainer.json` names none, or when you choose **Use Settings Image**. Key `containerImage`. All projects only. See [Agents in containers](Agent-Containers.md#what-you-need) |
| Advanced › Containers › Container network | On | **Off** starts agent containers without network access. Key `containerNetwork` (`on`, `off`). All projects only. See [Agents in containers](Agent-Containers.md#what-is-isolated) |

## Terminal

**Use Ghostty settings** comes first; see [Terminal](Terminal.md). Font, appearance and behavior apply to open terminals at once. Shell, shell arguments and scrollback are under **Advanced** and apply to new tabs.[^settings]

| Group | Setting | Default | Values |
|---|---|---|---|
| Font | Font | Default | Installed monospace fonts |
| Font | Font size | 13 | 9–24, steps of 1 with `−` and `+` |
| Font | Weight | Regular | Regular, Light, Medium, Bold |
| Font | Line height | 1.0 | 1.0–2.0, steps of 0.1 |
| Appearance | Color theme | Dark | Dark, Light, Black |
| Appearance | Cursor shape | Set by program | Set by program, Block, Bar, Underline |
| Appearance | Blinking cursor | On | |
| Behavior | Copy on select | Off | |
| Behavior | Confirm multi-line paste | On | Asks before a paste whose lines could run one by one |
| Behavior | Confirm close while running | On | A tab with a running program closes only on the second try |
| Behavior | New tab folder | Workspace root | Workspace root, current tab folder, home |
| Behavior | Bell | Off | Off, Sound, Flash screen |
| Behavior | Scroll speed | 1× | 0.25×, 0.5×, 0.75×, 1×, 1.5×, 2×, 3×, 5×. At 1× a trackpad scrolls as far as you move and a wheel notch scrolls three lines. Key `terminalScrollMultiplier`; the file accepts any value from 0.1 to 10 |
| Advanced › Shell | Shell | Login shell | Login shell, or a shell from `/etc/shells`. Choosing one adds a **Shell arguments** field |
| Advanced › Shell | Scrollback | Default (10 MB) | Default (10 MB), 1,000 lines, 10,000 lines, 100,000 lines |

### SSH logins

**Terminal → SSH logins** keeps the servers you sign in to. Each row has **Connect** and icons for **SFTP**, **Test**, **Edit** and **Delete**. Point at an icon to see its name. **SFTP** opens the server's [files](Workspaces-and-Tabs.md#files-on-a-server). A tab opened with a saved login signs in on its own, even if another terminal is already connected to that server. In a remote folder, the panels then use the newest terminal's connection.[^ssh-logins]

1. Click **Add**. To fill the form from a `Host` in `~/.ssh/config`, click **From SSH config**. cozzle only reads that file.
2. Enter the host and user, and choose how to sign in.
3. Click **Save**, then **Test**. The first time, a card shows the server's key fingerprint. Compare it with the server's and click **Allow**. The row shows **Sign-in works** and what the server allows, such as **SFTP only**.

| Field | Values |
|---|---|
| Name | The name shown in the list and used by `cozzle ssh open` |
| Host, Port, User | The server's address. The port is 22 when empty |
| Sign in with | **Password**, **Key file** (with an optional passphrase) or **SSH agent**. |
| Jump host (optional) | `user@host:port`. It signs in with your SSH config, key or agent, or you type its password in the terminal |

- Changing the host, port, user or method of a login asks for the password again, because a saved secret never moves to another server.
- If the row says that the server's key isn't accepted yet, cozzle couldn't show the card or you declined it. Click **Connect** and check the fingerprint there.
- If the server's key changed for a good reason, open **Edit** and click **Forget host key**. The next sign-in shows the new fingerprint.
- Where the secrets are kept: [Security and Privacy](Security-and-Privacy.md#saved-ssh-logins).

### What Test checks

**Test** finds out whether you can open a terminal on the server, copy files, or both. It never keeps you from using **Connect**.[^ssh-kind]

| The row shows | What you can use |
|---|---|
| **Shell and SFTP** | **Connect** and **SFTP** |
| **SFTP only** | **SFTP**. The server ends a terminal at once |
| **Shell only** | **Connect** |
| **SFTP works, the shell didn't answer** | **SFTP**. The server may allow no shell, or a startup file on the server may end it. cozzle can't tell which |
| Only **Sign-in works** | The server didn't say. Try **Connect** or **SFTP** |

To find out, **Test** signs in up to three times, and changes nothing on the server:

1. It runs `echo` with a random word. If the word comes back, there is a shell. If an OpenSSH server answers with its fixed line for accounts that allow only SFTP, and SFTP works, cozzle takes its word for it.
2. It starts SFTP. If no shell answered, it also reads the server's `/etc/passwd`, which names each account's shell. That file holds no passwords.
3. If the server refused to run the command, it asks for a shell and types nothing into it.

A login without a saved secret signs in with your own SSH config, certificates and agent. If the server is new to you, cozzle shows its key on a card first.

If the first sign-in fails, there is no second one, so a wrong password is tried once. cozzle waits up to 10 seconds for each answer after signing in. It keeps the result until you change the login or quit.

If a terminal you opened with **Connect** ends within 10 seconds and you typed nothing, cozzle runs the same check in the background. When the server allows only SFTP, a notification says so. Click it in the [notification list](Side-Panels.md#notifications) to open the server's files.

## Language servers

A language server is a program that gives the file editor code completion, go to definition and error marks for one language. The **Language Servers** category lists one server per language under **Servers**.[^lsp]

| State | What you see |
|---|---|
| Installed | The server's path. **Running** while it serves an open file |
| Not installed | **Install**. The line below names the install tool, such as **Installs with npm**; others are `brew`, `rustup`, `go` and `pipx` |
| Install tool missing | **Needs** with the tool's name, a disabled **Install**, and **How to Install**, which opens the tool's install page |
| Installing | **Installing…** |
| Install failed | An error icon, **Couldn't install** and **Try Again** |

To install a server:

1. Click **Install** next to the language.
2. A new terminal tab named `Install <language> Server` opens in the current workspace and runs the install command. Watch the output there.
3. When the command ends, the row shows the server's path, or **Try Again** if cozzle still cannot find the server.

- Install commands come only from the table built into cozzle. Files in a workspace cannot change them.
- The command runs from your home folder, so project files such as `.npmrc` do not affect it.
- Language servers start only in folders you trust. The category lists **Trusted folders** with **Remove**, and **Use servers inside the workspace**, which is off by default.
- cozzle looks for servers in the app's `PATH`, the `PATH` your login shell sets up (read once in the background, so servers installed through version managers are found even when cozzle starts from the Dock), and common places: `~/.cargo/bin`, `~/.local/bin`, `~/go/bin`, `~/.npm-global/bin`, `~/.bun/bin`, `~/.volta/bin`, `~/.deno/bin`, `~/Library/pnpm`, `~/.nvm/versions/node/*/bin` (newest first), fnm's default alias, `~/.asdf/shims`, mise shims, `/opt/homebrew/bin` and `/usr/local/bin`. A rustup `rust-analyzer` stand-in counts only when the component is installed.
- To use a server at another path, set `"servers": {"rust": "/absolute/path"}` in `~/.config/cozzle/language.json`. The page shows this path at the bottom.

## Browser

| Setting | Default | Description |
|---|---|---|
| Search engine | Google | Google, Bing, DuckDuckGo, Naver, Daum, Nate, Yahoo! JAPAN, Baidu, Qwant, WEB.DE, UOL. Text in the address bar that is not an address is searched here |
| New tab start page | Blank page | A blank page, or **Use current page**. Only `http` and `https` addresses are accepted |
| New tab screen size | Fit | Fit, mobile, tablet, PC, TV |
| Zoom | 100% | 75%, 90%, 100%, 110%, 125%, 150%, 175% |
| Open new-window links in default browser | Off | When off, a link or script that opens a new window opens it as a new browser tab in the same workspace, in the background. When on, it opens in the operating system's default browser. [Pop-ups](Browser.md#pop-ups) stay in cozzle either way |
| Browser engine | System web view | System web view or Chromium, for tabs opened after the next start. Chromium is the real engine, downloaded when you ask, not a changed user agent; extensions and passkeys don't run in it. Macs with Apple silicon only. With Chromium chosen, **Chromium engine** shows the download size and has **Download**, **Remove** and **Licenses**. Key `browser.engine`. See [Browser](Browser.md#chromium-tabs-optional) |
| Logins | | Saved logins, with **Add**. On Linux and Windows, first the vault's master password with **Create Vault** or **Unlock**, and **Lock**. See [Browser](Browser.md#saved-logins) |
| Ask before agents use saved logins | On | ⓘ explains what on and off do |
| Lock saved logins after | 15 minutes | Linux and Windows. How long the vault stays open without a sign-in, fill or save: 15 minutes, 1 hour, 4 hours, or **Only on quit, sleep or screen lock**. Unlock the vault to change it. Key `browser.loginVaultLock` (`"15m"`, `"1h"`, `"4h"`, `"quit"`). All projects only; a longer time written into the file has no effect until you choose it here or allow `cozzle settings set` on the request card. With the vault locked, `cozzle settings set` shortens the time only in the file. `cozzle settings get browser.loginVaultLock` prints the time in use. See [Browser](Browser.md#saved-logins) |
| Advanced › Site data | | **Clear…** → **Clear All**. This signs you out of every site, in [separate browser sessions](Browser.md#separate-sessions) too. On Windows and Linux the row also says when [session cookies aren't kept](Browser.md#staying-signed-in), and why |
| Advanced › Safe rendering | Automatic | Linux only. Turns on a WebKitGTK workaround for blank or crashing pages at the next launch: Automatic, On, Off. Key `browserSafeRendering`. See [Browser](Browser.md#linux-rendering). All projects only |

The search engine, start page, viewport size and zoom are pop-up buttons.

How sign-ins are kept is described in [Browser](Browser.md#staying-signed-in).

## Shortcuts

Lists every shortcut with the keys of your operating system. You cannot change keys here. See [Keyboard shortcuts](Keyboard-Shortcuts.md).

## What you can add

cozzle has no plug-in system for its own code. You can add these three kinds of things; everything else is built in or goes through the agent.

| You add | Where | How |
|---|---|---|
| A language server for a built-in language | **Language Servers** | **Install**, or point to your own build with `"servers": {"<id>": "/absolute/path"}` in `~/.config/cozzle/language.json`. Ids: `rust`, `typescript`, `python`, `go`, `c`, `java`, `kotlin`, `php`, `html`, `css`, `json`, `yaml`, `bash`, and the linters `eslint`, `biome`, `ruff` |
| A browser extension or user script | **Extensions** | See below and [Browser](Browser.md#extensions-and-user-scripts) |
| Snippets | `~/.config/cozzle/snippets/<language>.json` (yours), `<workspace>/.cozzle/snippets/<language>.json` (the project's) | Same file name as the language, such as `rust.json`; a later file wins for the same prefix |

- Syntax highlighting (35 languages) and the language server table are built into the app. A language server for another language, or a new highlighting grammar, needs a change in cozzle: open an issue (see [Feedback and issues](Feedback-and-Issues.md)).
- Workspace files can add snippets (text only) but not servers, commands or extensions, so opening a repository never runs its code.
- Debug adapter commands (debugpy, lldb-dap) come from `~/.config/cozzle/debug.json` or your PATH, never from the repository; a repository's `.cozzle/launch.json` runs only after you approve it. See [File Editor](File-Editor.md#debugger).

## Extensions

Install, turn on, turn off and delete browser extensions (folder, `.zip`, `.crx`) and user scripts (`.user.js`). A view shows what an item can read and change before it is added; each row shows it too. An item that needs your consent has **Review** in place of the switch. To delete one, click **Delete** and confirm with **Confirm Remove**. Extensions run on macOS 15.4 or later and on Windows; the Linux web view cannot load them, and the page says **Extensions aren't supported on this OS**. See [Browser](Browser.md#extension-compatibility) for what runs where.[^extensions]

## Settings file

User settings are in `~/.config/cozzle/settings.json` (`%USERPROFILE%\.config\cozzle\settings.json` on Windows). A project file, `.cozzle/settings.json`, has the same shape and holds only the keys it overrides.

```json
{
  "terminalFontSize": 13.0,
  "terminalTheme": "dark",
  "terminalShell": null,
  "bypassPermissions": false,
  "bypassAutoAllow": true,
  "bypassRemovals": "wider",
  "keepAwake": true,
  "systemNotifications": true,
  "language": "system",
  "usageDisplay": "remaining",
  "browser": {
    "searchEngine": "google",
    "startPage": null,
    "device": "fit",
    "zoom": 1.0,
    "externalLinks": false
  }
}
```

This is an excerpt. The file also holds every terminal setting: `terminalFont`, `terminalFontWeight`, `terminalLineHeight`, `terminalCursor`, `terminalCursorBlink`, `terminalCopyOnSelect`, `terminalPasteWarning`, `terminalConfirmClose`, `terminalBell`, `terminalShellArgs`, `terminalStartDir` and `terminalScrollback`.

- If the file is missing, cozzle uses the defaults.
- If a hand-edited file cannot be read (a JSON error, for example), cozzle keeps the settings it has and shows **Can't read settings.json; keeping current settings** once. Until the file reads again, changes in Settings are not written to it, so your edits are never overwritten.
- cozzle writes the file to a temporary file in the same folder and then swaps it in, so a crash while saving never leaves half a file.
- Unknown values become the default, and values out of range become the nearest limit.
- If saving fails, the Settings panel shows "Couldn't save settings:" and the reason.

## Other files cozzle uses

| Path | Contents |
|---|---|
| `<workspace root>/.cozzle/settings.json` | This project's settings. See [above](#your-settings-and-project-overrides) |
| `~/.config/cozzle/session.json` | Workspaces, tabs, split view and sidebars to restore. See [Session restore](Getting-Started.md#session-restore) |
| `~/.config/cozzle/browser-session-cookies.plist` or `.sealed` | Browser session cookies (macOS: mode 600; Windows and Linux: encrypted) |
| `~/.config/cozzle/extensions/`, `userscripts/`, `extensions.json`, `extension-consents.json` | Installed extensions and user scripts, the list of turned-off items, and the fingerprints you allowed |
| `~/.config/cozzle/language.json` | Trusted folders for language servers, the workspace server switch and server paths |
| `~/.config/cozzle/computer-use.json` | The value you last chose for [computer use](Computer-Use.md). It can only lower what the system allows |
| `~/.config/cozzle/computer-use-ask` | Linux, Windows: computer use is on and asks every time |
| `/var/lib/cozzle-computer-use/` | Linux: an administrator confirmed computer use without asking |
| Registry `HKEY_LOCAL_MACHINE\SOFTWARE\cozzle\ComputerUse` | Windows: an administrator confirmed computer use without asking |
| `~/.cache/cozzle/avatars-v2/` | Commit author avatar cache |
| `~/.cache/cozzle/bin-<id>/` | The `cozzle` command link for cozzle terminals |

[^app]: [src/app.rs](../../src/app.rs), [src/settings_view.rs](../../src/settings_view.rs)
[^settings]: [src/settings.rs](../../src/settings.rs)
[^ssh-logins]: [src/ssh_logins.rs](../../src/ssh_logins.rs), [src/ssh_logins_view.rs](../../src/ssh_logins_view.rs)
[^ssh-kind]: [src/ssh_kind.rs](../../src/ssh_kind.rs)
[^extensions]: [src/extensions.rs](../../src/extensions.rs)
[^update]: [src/update.rs](../../src/update.rs)
[^lsp]: [src/lsp/servers.rs](../../src/lsp/servers.rs)
