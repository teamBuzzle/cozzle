**English** | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="cozzle icon"></p>

# cozzle

<p align="center">
  <a href="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml"><img src="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/teamBuzzle/cozzle"><img src="https://api.scorecard.dev/projects/github.com/teamBuzzle/cozzle/badge" alt="OpenSSF Scorecard"></a>
  <a href="https://www.bestpractices.dev/projects/17648"><img src="https://www.bestpractices.dev/projects/17648/badge" alt="OpenSSF Best Practices"></a>
  <a href="https://codecov.io/gh/teamBuzzle/cozzle"><img src="https://codecov.io/gh/teamBuzzle/cozzle/graph/badge.svg" alt="Test coverage"></a>
  <a href="https://api.reuse.software/info/github.com/teamBuzzle/cozzle"><img src="https://api.reuse.software/badge/github.com/teamBuzzle/cozzle" alt="REUSE compliant"></a>
  <a href="https://slsa.dev"><img src="https://slsa.dev/images/gh-badge-level3.svg" alt="SLSA Build Level 3"></a>
  <a href="https://github.com/teamBuzzle/cozzle/releases"><img src="https://img.shields.io/github/downloads/teamBuzzle/cozzle/total?label=downloads" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-blue" alt="Platforms: macOS, Windows and Linux">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
</p>

cozzle is an Agentic Development Environment (ADE): one native window where you and your coding agents (Claude Code and Codex) share terminals, a browser, Git history and files. It is built by team Buzzle in Rust with [gpui](https://www.gpui.rs/).

<p align="center"><img src="assets/screenshots/agent-demo-v2.gif" alt="An agent marks an overflowing button on the page, fixes it and checks it; several agents show their state side by side; a permission request is answered from a card"></p>

## Highlights

- **Agents use the browser you see.** Claude Code and Codex open pages, click, fill forms, read the console and network, and draw boxes and labels on the page, all in the browser tab in front of you.
- **Try one task with several agents, then compare.** Each agent works in its own git worktree. **Try with Several Agents…** starts them on the same task, **Compare Side by Side** shows the results in columns, and **Merge This and Close the Others** keeps the best one.
- **Made for running several agents.** Split the view into panes. A tab whose agent waits for you gets a yellow dot, tabs show unread counts, and **Needs You** sits at the top of Notifications.
- **Answer permission prompts without finding the terminal.** Claude Code's permission requests and questions, and the permission requests of Qwen Code, GitHub Copilot CLI and OpenCode, show as a card; click **Allow**, **Deny** or an option, jump there with **Go to Terminal**, or use the buttons in the system notification.
- **Hand code to an agent from the editor.** **Fix with Agent** on a problem and **Ask Agent** on a selection send code only when you click, and a proposed change is applied only when you approve it.
- **Sessions come back.** Reopen cozzle and your workspaces, tabs, panes and browser addresses return, and agents continue where they left off. Quit with **Keep Running in Background** and the terminals keep running.
- **Plan limits and context in the status bar.** 5-hour and weekly limits and the context left for each running agent, read locally from Claude Code's status line.
- **Native, local-first, MIT.** Rust + gpui, the Ghostty terminal engine and the system web view. No account, no cozzle server, no telemetry.

<table>
  <tr>
    <td><img src="assets/screenshots/main-window.png" alt="Terminal, file tree and status bar"></td>
    <td><img src="assets/screenshots/graph-tab.png" alt="Git graph tab"></td>
  </tr>
</table>

## Install

macOS (Apple silicon and Intel). Run this in a terminal (recommended):

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

It downloads the latest release, checks it against `SHA256SUMS.txt` and puts `cozzle.app` in `/Applications` (or `~/Applications`). When a new version is out, cozzle shows **Update Now** and updates itself the same way.

With Homebrew:
```sh
brew install --cask teambuzzle/cozzle/cozzle
```

You can also download the `.dmg` from [Releases](https://github.com/teamBuzzle/cozzle/releases). The app is not signed with an Apple Developer ID, so macOS blocks the first launch, and on macOS 15 and later right-click → Open no longer gets past it. The install command above avoids this because it clears the download quarantine flag. With the `.dmg`, try to open cozzle once, then go to System Settings → Privacy & Security and click **Open Anyway**, or run `xattr -dr com.apple.quarantine /Applications/cozzle.app`.

Linux (x86_64 and aarch64; glibc 2.39 or later, such as Ubuntu 24.04, with WebKitGTK 4.1): the same command puts `cozzle` and `cozzle-cli` in `~/.local/bin` and a menu entry in `~/.local/share/applications`. Run it again to update; **Update Now** on the update card also replaces both files in place.

Windows (x86_64): download `cozzle-<version>-windows-x86_64.zip` from [Releases](https://github.com/teamBuzzle/cozzle/releases), unzip it and run `cozzle.exe`. The binaries are not code-signed, so SmartScreen may warn on first launch (More info → Run anyway).

## Features

Every feature is listed here in one line. Commands, options and setting names are in the [wiki](docs/wiki/Home.md).

**Workspaces, tabs and panes** ([details](docs/wiki/Workspaces-and-Tabs.md))
- Open several project folders as workspaces, each with its own tabs.
- **Open Remote Folder…** opens `user@host:/path` over your system `ssh`: terminals and agents run on that host and reconnect after a restart; the Files, Search and Source Control panels and the file editor work on the server through the same connection ([details](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)).
- **Open Remote Folder…** opens `user@host:/path` over your system `ssh`: terminals and agents run on that host and reconnect after a restart (files and Git panels stay local only) ([details](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)).
- **New Agent in Container** runs Claude Code or Codex in `docker` or `podman` that sees only the workspace folder: no home folder, SSH keys or other repositories, all capabilities dropped, and the login kept in a volume ([details](docs/wiki/Agent-Containers.md)).
- Four kinds of tab: terminal, browser, Git graph and file editor.
- Split the view into panes, each with its own tab bar; drag a tab to the edge of a pane to split there, and drag a border to resize.
- Rename, reorder, duplicate and close tabs; a tab's icon shows the program or page in it.
- **Copy Tab ID** in a tab's right-click menu or the command palette copies the number agents use, so you can say "control tab 7"; the tab's tooltip shows it too.
- The command palette runs any action by name.
- Hold `⌘` for a few seconds to see shortcut hints on buttons and tabs.
- Resize or hide the left sidebar and the right panel.
- Session restore: reopen cozzle and your workspaces, tabs, panes, browser addresses and open files come back.
- Motion is switched off when the system's reduce motion setting is on.

**Parallel agents** ([details](docs/wiki/Workspaces-and-Tabs.md#worktree-per-agent))
- One git worktree per agent: start Claude Code, Codex or a terminal in its own worktree and branch from a repository's right-click menu.
- A worktree opens as a workspace under its repository and shows its branch and uncommitted changes.
- **Merge and Close Worktree** brings the branch back into the repository and cleans up; **Close Worktree** keeps the branch.
- **Try with Several Agents…** gives the same task to up to four agents, each in its own worktree.
- **Compare Side by Side** shows one column per attempt, with its changes and a preview of its page.
- **Take This File** copies one file from another attempt.
- **Merge This and Close the Others** keeps the attempt you choose.
- Nothing is forced: a conflict stops and opens the Git graph, and uncommitted work is never thrown away without asking.
- Agents can start and merge worktrees themselves with the cozzle CLI.

**GitHub, GitLab, Gitea, Forgejo, Bitbucket** ([details](docs/wiki/GitHub.md))
- The Git panel shows the branch's pull request with its checks, review decision and unresolved comments, through your signed-in `gh`. **Create PR**, **Merge** (confirmed inline), and send failing check logs or review comments to the agent in one click.
- **Issues** lists the repository's open issues; **Start** creates a worktree, opens a `#123` tab and starts your agent on the issue. More issues than the agent limit wait in a queue.
- The same works on GitLab (gitlab.com and self-hosted) through your signed-in `glab`, and on Gitea and Forgejo through `tea` (without review comments and logs). Bitbucket gets links only. Self-hosted servers are known by name or by the `gitHosts` setting; any other server is plain git.

**Agents and attention** ([details](docs/wiki/AI-Agents.md))
- Run `claude` or `codex` in a cozzle terminal as usual; cozzle tells the agent how to use the browser, terminals and editor, with nothing to set up.
- Each agent's tab row shows its branch and state: a pulsing **Working**, **Needs Input** or **Done**.
- Notifications for finished turns, permission requests and messages from agents, in the app and as system notifications; click one to go to its tab.
- System notifications can be turned off per kind (**Needs input**, **Turn done**, **Failures**), and so can their **Sound** ([details](docs/wiki/Settings.md#general)).
- When several tabs resume the same Claude Code session, only the newest tab gets its state and notifications ([details](docs/wiki/AI-Agents.md#subagents)).
- Each tab shows its unread count, and **Needs You** gathers every open request at the top of Notifications.
- Permission card: answer a permission, question or plan approval with **Allow**, **Allow for Session**, **Deny** or an option row (for multiple choice, tick several and **Submit**); **Go to Terminal** opens the tab that asked, **×** closes the card, and it goes away once the request is answered anywhere. On macOS and Linux the system notification has the buttons too ([details](docs/wiki/AI-Agents.md#answer-permissions-and-questions-from-cozzle)).
- Subagents are listed under the tab that started them, with their state: **Running**, **Needs Input**, **Done**, **Failed**, **Cancelled** or **Unknown**; click one to watch its live, read-only log beside the lead ([details](docs/wiki/AI-Agents.md#subagents)).
- Agent team teammates open as terminal tabs beside their lead.
- Agents control any tab by its ID: type into terminals, send keys such as Ctrl+C, wait for output, read an editor's unsaved text, save, reload and move tabs. Before an agent types into a terminal tab it did not create, a card asks you: **Allow**, **Allow for This Tab** or **Deny** ([details](docs/wiki/Cozzle-CLI.md#typing-into-other-tabs)).
- The status bar shows each running agent's model, remaining context and plan limits (5-hour, weekly, per-model weekly and extra usage).
- The Agent panel shows what Claude Code and Codex load in the workspace: rules, skills, subagents, commands, MCP servers and hooks.
- The Sessions list shows recent sessions; **Resume This Session** continues one.
- After a restart, agents that were running continue their sessions in the same tabs.
- Keep awake: the computer does not sleep while an agent works.
- Skip permission prompts: an optional switch, off by default.
- Other terminal agents: Gemini CLI, Qwen Code, GitHub Copilot CLI and OpenCode report Working, Needs Input and Done through hooks cozzle hands them at launch, and Gemini CLI, Qwen Code and OpenCode also show their model and context in the status bar. Goose, Amp, Aider, Cursor CLI, Kiro CLI and Crush get their tab name, Working from output and Needs Input from their own notifications or bell. All of them get session restore where they document one; permission requests of Qwen Code, GitHub Copilot CLI (in its default mode) and OpenCode get the card with **Allow** and **Deny**, answered through their own hooks, while Gemini CLI, Codex and the rest are answered in the terminal (**Go to Terminal**) ([details](docs/wiki/AI-Agents.md#agent-support-levels)).

**Terminal** ([details](docs/wiki/Terminal.md))
- Terminal tabs run on the Ghostty terminal engine and can use your Ghostty font and colors.
- Terminals keep running when cozzle restarts or updates.
- When you quit while something runs, choose **End All and Quit** or **Keep Running in Background**.
- A tab is named after the program running in it, such as Claude Code or `npm run dev`.
- Find text in the terminal, including the scrollback.
- Click a link to open it in the cozzle browser or your default browser, or to copy it.
- Paste an image for Claude Code or Codex to read; files paste as paths, and a multi-line paste asks first.
- Right-click menu: copy, paste, clear, split and open a new terminal in the same folder.
- Font, size, color theme, cursor, bell, scroll speed and scrollback settings ([details](docs/wiki/Settings.md#terminal)).
- macOS line-editing keys such as `⌘←` and `⌥⌫` work as in other apps.
- Closing a tab with a running program asks first.

**Browser** ([details](docs/wiki/Browser.md))
- Browser tabs use the operating system's web view; sign in once and every tab stays signed in, also after a restart.
- The address bar opens web addresses and local files, and searches with the search engine you choose.
- Device presets: fit, mobile, tablet, PC and TV sizes; in a narrow pane the row scrolls sideways.
- Agents click, type, read the page, the console and the network in the tab you see.
- Agents draw boxes, highlights, arrows and labels on the page to show you what they mean.
- Page tools (WebMCP): when a site offers tools for AI agents, agents use them instead of clicking through the page.
- Design Mode (macOS): click an element on the page and type what should change; your agent gets its selector, styles and a screenshot ([details](docs/wiki/Browser.md#design-mode)).
- Page dialogs (alert, confirm, prompt) show as a card in their tab, so other tabs stay usable (macOS).
- Downloads go to your Downloads folder.
- Saved logins (macOS): passwords stay in the Keychain, and agents fill them on the exact site without ever seeing them; by default cozzle asks you first; after you sign in by hand, a bar offers to save or update the password ([details](docs/wiki/Browser.md#saved-logins)).
- Passkeys stay with you: only you can start a passkey request, never an agent (on macOS this needs a build with Apple's passkey entitlement, which the current releases do not have).
- Extensions (macOS 15.4 or later) and user scripts, installed only by you.
- Web inspector, zoom, a start page for new tabs, and printing on macOS.

**Git** ([details](docs/wiki/Git-Graph.md))
- Git graph tab: commit lanes, branch and tag labels, author avatars, search, commit details with the changed files, and columns you can resize by dragging (the table and toolbar scroll sideways in a narrow tab).
- The graph stays current by fetching in the background.
- Toolbar: fetch, pull, push, publish a branch, create a branch and stash.
- Graph actions from the right-click menu: check out, create branches and tags, cherry-pick, revert, merge, rebase, reset, squash, drop, edit a message, compare commits and open on the code host (GitHub, GitLab, Bitbucket, Gitea, Forgejo).
- Stashes appear on the graph: apply, pop, show, branch from or drop them.
- Conflicts bar: shows the operation and the conflicted files, with **Accept Current**, **Accept Incoming** and **Accept Both** per file or per conflict.
- Conflicts with a certain answer are resolved for you, and a resolution you made once is reused.
- Actions that lose work (hard reset, force push, deleting a branch or tag) ask first.
- Source Control panel: see changes per repository, stage, unstage, discard, commit, Commit & Push, Commit & Sync, amend, switch branches and stash.
- Comment on lines of a change in that panel and **Send** the comments to the agent that last edited the file ([details](docs/wiki/Side-Panels.md#source-control)).

**Files and editor** ([details](docs/wiki/File-Editor.md))
- File tree with Git status colors and a right-click menu to create, rename, move, copy and delete (to the Trash).
- **AI Editing** under the tree lists the files an agent is editing or just edited, with the agent's name.
- Editor tabs with syntax highlighting for 35 languages, including TypeScript, Python, Go, Rust, Java, Swift, C/C++, Dart, Vue and Dockerfile.
- Optional Vim keys: normal, insert and visual modes, operators with motions and text objects, counts, `.` repeat, registers and `:w`/`:q` ([details](docs/wiki/File-Editor.md#vim-keys)).
- **Checkpoints** under the tree: each agent turn's files are saved apart from your Git history; see what changed since a turn or restore files to it.
- Editing: multiple cursors and column selection, expand selection by syntax, go to file, go to symbol, back and forward, and change bars against the last commit with **Revert Change**.
- Language servers: completion, hover and signature cards, go to definition, find references and implementations, rename across files with a preview, format (also on save) and workspace symbols, all in the right-click menu and the command palette.
- For the heaviest work, hand it to the agent beside the editor: **Ask Agent**, **Fix with Agent**, or Claude Code and Codex in a terminal.
- Debugger for Python (debugpy) and C, C++, Rust and Swift (lldb-dap): breakpoints with conditions, step controls, call stack, variables, watch expressions and a debug console ([details](docs/wiki/File-Editor.md#debugger)).
- Large files: up to 20 MB open for editing and up to 50 MB read-only, with long-line wrapping and language servers turned off where they would slow typing ([details](docs/wiki/File-Editor.md)).
- Problems are shown inline, colored by severity, with the message at the end of the line.
- A problem count in the corner; `F8` and `⇧F8` go to the next and previous problem.
- Quick fixes for a problem, from its hover card or the keyboard.
- **Fix with Agent** sends a problem to Claude Code or Codex.
- **Ask Agent** asks about the selected lines; a proposed change shows as a diff that you **Apply** or **Discard**.
- A one-off answer stops after 3 minutes by default; the limit is a setting ([details](docs/wiki/File-Editor.md#fix-with-agent-and-ask-agent)).
- Commit info on the cursor line: who changed it, when and in which commit; hover for details.
- Plain-language file errors with actions: **Reload from Disk** or **Keep My Changes** when a file changed on disk, and **Retry** when a save fails.
- Language-server hints with one click: **Trust** the folder, **Install** a missing server or **Retry** a stopped one.
- A tab with unsaved changes is marked, and closing it asks first.

**Search** ([details](docs/wiki/Side-Panels.md#search))
- Search the whole workspace as you type, with match case, whole word and regular expression.
- Limit the search to files you include or exclude.
- Replace one match, one file or everything.

**Settings and updates** ([details](docs/wiki/Settings.md))
- Pick where settings are saved at the top of Settings: **Save for all** projects, or **Save to project** in a file your team can share.
- Search the settings by name.
- The interface comes in 8 languages and follows the system language by default.
- **Permissions** shows what cozzle may use on macOS; **Camera** and **Microphone** ask macOS for access first, for websites that need them ([details](docs/wiki/Settings.md)).
- **Update Now** downloads the new version, checks its signature and checksum, and restarts where you were, with terminals still running ([details](docs/wiki/Security-and-Privacy.md#update-signatures)).
- A list of every shortcut, and a full menu bar on macOS.
- If cozzle crashes or its window stops responding, it saves a report on your computer (nothing is sent) and says so at the next launch; click to show the file and attach it to an issue ([details](docs/wiki/Feedback-and-Issues.md#crash-and-hang-reports)).

**Privacy**: everything runs on your machine, with no telemetry. Every network request cozzle makes is listed in [Why enterprises can trust cozzle](#enterprise).

## cozzle CLI for agents

`cozzle` is a command that controls the app from inside a cozzle terminal: tabs, the browser, files, worktrees and notifications. Agents get it and its guide automatically when you start `claude` or `codex` in a cozzle terminal, so there is nothing to set up. For example, `cozzle browser open http://localhost:3000` opens a page in the browser tab you see.

Every command is in the [cozzle CLI](docs/wiki/Cozzle-CLI.md) wiki page.

## Keyboard shortcuts

| Action | macOS |
|---|---|
| Command palette | `⇧⌘P` |
| New terminal / browser / Git graph tab | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| Split right / down with a new terminal | `⌘D` / `⇧⌘D` |
| Next / previous tab | `⇧⌘]` / `⇧⌘[` |
| Go to tab 1–10 / workspace 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| Files / Source Control / Search / Agent | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| Ask Agent (in the editor) | `⇧⌘I` |
| Settings | `⌘,` |

All shortcuts, and the keys for Linux and Windows, are in [Keyboard shortcuts](docs/wiki/Keyboard-Shortcuts.md).

<a id="enterprise"></a>
## Why enterprises can trust cozzle

**Local first.** cozzle runs entirely on your machine. It has no cozzle account, no cozzle server, and it does not upload your code, files, terminal output or prompts anywhere. What your agents send to their own providers is between you and those tools; cozzle does not proxy or log it.

**No telemetry.** cozzle's source contains no analytics, usage tracking or crash reporting. You can check this yourself: every outbound request is listed below.

<a id="network-access"></a>
**Network access, in full.** Apart from pages you (or an agent) open in a browser tab, cozzle makes only these requests:

| When | Request | What is sent |
|---|---|---|
| A Git graph tab shows commit authors | Avatar image from Gravatar (`gravatar.com/avatar/<md5>`). For `users.noreply.github.com` addresses, from GitHub (`avatars.githubusercontent.com`, `github.com`). When the repository's `origin` is on github.com, first `GET https://api.github.com/repos/<owner>/<repo>/commits` to find the author's GitHub avatar | Gravatar: only the MD5 hash of the author email. GitHub noreply: the user id or login that is already public in the address. GitHub API: the repository name and commit hashes, never the email and no sign-in token. Images are cached in `~/.cache/cozzle/avatars-v2`. A "no image" answer is remembered for a day; network errors are not remembered. |
| You type words that are not an address into the browser address bar | A search on the engine chosen in Settings → Browser → Search engine: Google (default), Bing, DuckDuckGo, Naver, Daum, Nate, Yahoo! JAPAN, Baidu, Qwant, WEB.DE or UOL | Only the text you typed. |
| cozzle checks for a new version: 10 seconds after launch, then every 6 hours, and when you choose Check for Updates… in the menu | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. **Update Now** then downloads the release zip and `SHA256SUMS.txt` from `github.com`, `release-assets.githubusercontent.com` and `objects.githubusercontent.com`. In a build from source, **Install** instead runs `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` in a visible terminal tab, which fetches the script from `raw.githubusercontent.com` and then the release files above. | Nothing. No sign-in, only the header `User-Agent: cozzle/<version>`. To stop the automatic check, turn off Settings → General → Check for updates automatically, or set `"updateCheck": false` in `~/.config/cozzle/settings.json`. A workspace settings file cannot turn it off or on. |

**Claude usage needs no network.** cozzle does not read your Claude Code sign-in token or the Keychain, and it calls no usage API. The model, context and plan limits come from Claude Code's own status line on your machine, and Codex usage from its session log. ([how it works](docs/wiki/Security-and-Privacy.md#how-cozzle-gets-claude-usage))

**The CLI is local and scoped.** The `cozzle` command reaches the app only on this computer, with a random token that only terminals opened by cozzle receive. Other computers cannot reach it, and requests without the token are rejected. ([details](docs/wiki/Security-and-Privacy.md#the-cozzle-cli-channel))

**No remote control from phones, on purpose.** cozzle has no mobile app, relay server or pairing feature for driving your agents from a phone or another network. Such a feature would mean a cloud relay or an open port that can type into terminals holding your code and credentials, so cozzle leaves it out for enterprise use. Everything is driven from the computer it runs on.

**Updates are signed.** Every release's checksum file is signed with the team's own key, and cozzle refuses to install an update whose signature or checksum does not match. ([details](docs/wiki/Security-and-Privacy.md#update-signatures))

**What cozzle keeps on disk.** Settings, the state to restore, and browser cookies and site data so you stay signed in. cozzle never stores Claude or Codex tokens or keys. Settings → Browser → Advanced → Site data → **Clear…** removes the browser data. ([every file](docs/wiki/Security-and-Privacy.md#what-stays-on-disk))

**Agents never see saved passwords, and saved logins are macOS only.** Passwords stay in the macOS Keychain, where an item belongs to the app that saved it. On Linux and Windows the password stores can be read by any app that runs as the same user, so cozzle does not save logins there. Agents can fill a login on the exact site but cannot read it, and only you can start a passkey request. ([details](docs/wiki/Browser.md#saved-logins))

**You control agent permissions.** Skipping permission prompts is off by default, and only you can turn it on, in Settings. A settings file that comes with a project can turn it off but never on. ([details](docs/wiki/AI-Agents.md#skip-permission-prompts))

**Content that agents read is treated as data.** Web pages, files, terminal output and other agents' output can contain text written to steer an agent. cozzle's guide tells agents to take instructions only from you and to ask before acting on a request that came from content. ([details](docs/wiki/Security-and-Privacy.md#content-that-agents-read))

**Limits on agents that start agents.** One request starts at most 4 agents, a repository holds at most 8 worktrees from such runs, and you get a notification every time an agent starts others. The task is passed as data and is never run as a command. ([details](docs/wiki/Security-and-Privacy.md#agents-started-on-a-task))

**Fix with Agent and Ask Agent send code only when you click.** A one-off answer can read files but cannot run commands or change files, and a proposed change is applied only when you click **Apply**. ([details](docs/wiki/Security-and-Privacy.md#fix-with-agent-and-ask-agent))

**Project files cannot run code.** A settings file that comes with a repository can change only appearance and convenience settings, and language servers start only in folders you trust. ([details](docs/wiki/Security-and-Privacy.md#workspace-settings-file))

**Conservative Git actions.** The Git graph asks before a hard reset, a force push and every branch or tag deletion. A force push uses only the safe form, which refuses to overwrite remote commits you have not fetched. ([details](docs/wiki/Security-and-Privacy.md#git-graph))

**Open source, auditable.** cozzle is MIT licensed. The whole app is a single Rust codebase you can read, build and audit yourself.

**Permissive license, no strings for business use.** cozzle is released under the [MIT License](LICENSE). Companies can use it internally or commercially, modify it and redistribute it without fees, sign-ups or seat counts, and never have to publish their own code. The only condition is keeping the copyright and license notice in copies of cozzle; it is provided as is, without warranty. No dependency is GPL-only. ([details](docs/wiki/Security-and-Privacy.md#license))

## How cozzle is checked

- **Every push and pull request** builds and tests cozzle on macOS, Linux and Windows, and runs Clippy with warnings as errors.
- **Dependencies** are checked with cargo-deny against the RustSec advisory database and a license allowlist that fits MIT, and come only from crates.io. Dependabot proposes updates weekly.
- **Static analysis** with CodeQL, and a weekly OpenSSF Scorecard of the repository's security practices (badge above).
- **Property tests and fuzzing** throw random input at the parsers that read outside data (Git output, server responses, remote URLs, snippets), so a malformed input cannot crash the app. Fuzzing runs on every pull request and weekly.
- **Releases** are built by the release workflow, with signed checksums, a Sigstore signature, SLSA Build Level 3 provenance and a CycloneDX SBOM.

Details: [Reliability and supply chain](docs/wiki/Reliability-and-Supply-Chain.md).

## For organizations

- **Settings your IT team fixes.** A macOS configuration profile pushed by your MDM, a Windows registry key or a Linux file can turn off skipping permission prompts, extensions, user scripts, saved logins, update checks, Fix with Agent / Ask Agent, remote folders and Design Mode, keep **Ask before agents use saved logins** on, and limit which agents cozzle works with and how many start at once. Those rows show **Managed by your organization**, and users cannot change them.
- **Verifiable downloads.** Every release file carries GitHub build provenance (`gh attestation verify <file> -R teamBuzzle/cozzle`) and a signed checksum, so a security team can approve cozzle even before it has platform code signing ([details](docs/wiki/Security-and-Privacy.md#update-signatures)).
- **A local audit log.** One line per agent action (commands, pages opened, permission answers, login fills, worktree merges) in a file only on this computer. Passwords and typed text are never written.
- **Works behind a company proxy.** Terminals keep your proxy and certificate settings, and cozzle's own update check follows the system proxy.

How to set it up, with example files: [For organizations](docs/wiki/For-Organizations.md).

Security questionnaire: [Enterprise and security review](docs/wiki/Enterprise-and-Security-Review.md).

## Build from source

Requires a recent stable Rust toolchain (edition 2024).

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # builds target/release/cozzle and target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # open folders as workspaces; no argument restores the last session
```

On macOS, `scripts/bundle-dev.sh release` builds and opens a development `cozzle.app`. Requirements and the details are in [Getting started](docs/wiki/Getting-Started.md#build-from-source).

## Platform support

- **macOS**: the primary platform. cozzle is developed and used daily on macOS.
- **Linux** (x86_64, aarch64) **and Windows** (x86_64) are first-class: built and tested in CI on every push to `main`, on pull requests and every week. Terminals, agents, Git, files, the browser, **Update Now** (in place, signature checked), keep-awake, notifications and saved logins work the same as on macOS. Saved logins are kept in an encrypted vault that you unlock with a master password, because these systems let any program you run read their password stores. Only on macOS: Design Mode, browser extensions, page dialog cards, `browser screenshot`, the save-password bar, the request card before agents use saved logins, and the menu bar. On Windows, notifications have no buttons and terminals end when the app quits (no terminal host). Full table: [Platform support](docs/wiki/Platform-Support.md). Agent integration requires zsh, bash or sh.
- The interface is available in English, Korean, Japanese, Simplified Chinese, Spanish, Brazilian Portuguese, German and French. Choose it in Settings → General → Language; by default it follows the system language.

## Contributing / Feedback

cozzle is built by the Buzzle team, and pull requests from anyone are welcome. For a bigger change, open an issue first to agree on the approach, then follow the [pull request steps](CONTRIBUTING.md#pull-requests). You can also [open an issue](https://github.com/teamBuzzle/cozzle/issues/new/choose) as a bug report, a feature request or a question. Questions can be written in any language. How-to guides live in the [wiki](https://github.com/teamBuzzle/cozzle/wiki).

Why: cozzle runs next to your terminals, browser sessions and credentials, so a team member reviews every line of an outside pull request, and only team members merge. That keeps the supply-chain path closed and the privacy promises checkable. The MIT license still lets you audit, fork and change everything. [Read more](CONTRIBUTING.md#why-cozzle-works-this-way).

Who maintains it: the Buzzle team, which has built and run Buzzle continuously since February 2022. cozzle is the tool the team uses every day to build Buzzle, so it is maintained because the team depends on it: frequent signed releases, weekly dependency and upstream checks, and an MIT license that lets your organization build and sign its own copy at any time. [Details](SECURITY.md#who-maintains-cozzle-and-for-how-long).

Please report security vulnerabilities privately through a [security advisory](https://github.com/teamBuzzle/cozzle/security/advisories/new), not a public issue. See [SECURITY.md](SECURITY.md) and [CONTRIBUTING.md](CONTRIBUTING.md).

Project documents: [Governance](GOVERNANCE.md), [Code of conduct](CODE_OF_CONDUCT.md), [Roadmap](ROADMAP.md), [Architecture](docs/ARCHITECTURE.md), [Assurance case](docs/ASSURANCE_CASE.md).

## License

MIT. See [LICENSE](LICENSE).
