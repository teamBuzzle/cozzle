**English** | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<h1 align="center"><img src="assets/icon/cozzle-512.png" width="56" height="56" alt="" align="absmiddle"> cozzle</h1>

<h3 align="center">The ADE for web developers</h3>

<p align="center">
  <a href="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml"><img src="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/teamBuzzle/cozzle"><img src="https://raw.githubusercontent.com/teamBuzzle/cozzle/badges/scorecard.svg" alt="OpenSSF Scorecard"></a>
  <a href="https://www.bestpractices.dev/projects/17648"><img src="https://www.bestpractices.dev/projects/17648/badge" alt="OpenSSF Best Practices"></a>
  <a href="https://codecov.io/gh/teamBuzzle/cozzle"><img src="https://codecov.io/gh/teamBuzzle/cozzle/graph/badge.svg" alt="Test coverage"></a>
  <a href="https://api.reuse.software/info/github.com/teamBuzzle/cozzle"><img src="https://api.reuse.software/badge/github.com/teamBuzzle/cozzle" alt="REUSE compliant"></a>
  <a href="https://slsa.dev"><img src="https://slsa.dev/images/gh-badge-level3.svg" alt="SLSA Build Level 3"></a>
  <a href="https://github.com/teamBuzzle/cozzle/releases"><img src="https://raw.githubusercontent.com/teamBuzzle/cozzle/badges/downloads.svg" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-blue" alt="Platforms: macOS, Windows and Linux">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
</p>

<p align="center">When your agent fixes web UI, it checks the result itself in the same browser tab you're looking at. Your terminal, browser and Git are in one window. The agent works on sites you're signed in to, and it never sees your passwords.</p>

<p align="center"><img src="assets/screenshots/agent-demo-v2.gif" alt="An agent marks an overflowing button on the page, fixes it and checks it; several agents show their state side by side; a permission request is answered from a card"></p>

## Install

**macOS** (Apple silicon and Intel). Run this in a terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

The script downloads the latest release, checks it against `SHA256SUMS.txt` and puts `cozzle.app` in `/Applications` (or `~/Applications`). When a new version is out, cozzle shows **Update Now** and updates itself the same way.

Or with Homebrew:

```sh
brew install --cask teambuzzle/cozzle/cozzle
```

You can also download the `.dmg` from [Releases](https://github.com/teamBuzzle/cozzle/releases). The app is not signed with an Apple Developer ID, so macOS blocks the first launch, and since macOS 15 right-click → Open no longer gets past it. The install command and Homebrew avoid this because they clear the download quarantine flag. With the `.dmg`, try to open cozzle once, then go to System Settings → Privacy & Security and click **Open Anyway**, or run `xattr -dr com.apple.quarantine /Applications/cozzle.app`.

**Linux** (x86_64 and aarch64; glibc 2.39 or later, such as Ubuntu 24.04, with WebKitGTK 4.1). The same command puts `cozzle` and `cozzle-cli` in `~/.local/bin` and a menu entry in `~/.local/share/applications`. Run it again to update, or click **Update Now** on the update card, which replaces both files in place. To install for every user and update with your package manager instead, add cozzle's signed repository once ([steps](docs/wiki/Getting-Started.md#install-with-apt-or-dnf-linux)), then run `sudo apt install cozzle` (Ubuntu 24.04 or later, Debian 13) or `sudo dnf install cozzle` (Fedora 44 or later). Its signing key is `8860E4F23953A5690FEEE3F724467D7DF2CC1F4B`, valid until 2031-12-26.

**Windows** (x86_64). Download `cozzle-v<version>-windows-x86_64.zip` from [Releases](https://github.com/teamBuzzle/cozzle/releases), unzip it and run `cozzle.exe`. The binaries are not code-signed, so SmartScreen may warn on first launch (More info → Run anyway).

**With a prompt** (macOS, Linux and Windows). If you already use a coding agent such as Claude Code, Codex or Gemini CLI, paste this into it:

```text
Install cozzle (https://github.com/teamBuzzle/cozzle) on this computer.
Download https://raw.githubusercontent.com/teamBuzzle/cozzle/main/docs/AGENT_INSTALL.md with curl, read all of it, then follow it.
Ask me before anything that needs my password or replaces an installed cozzle.
Answer in my language.
```

The agent follows the [install steps for agents](docs/AGENT_INSTALL.md). It checks the download against `SHA256SUMS.txt` and asks before it replaces an installed cozzle. At the end it tells you the version, where cozzle is and how to remove it. You get the same files as above, so what this section says about missing signatures applies here too.

Details and troubleshooting: [Getting started](docs/wiki/Getting-Started.md#1-install).

It works with Claude Code, Codex and other terminal agents. ADE stands for Agentic Development Environment. Team Buzzle builds cozzle in Rust with [gpui](https://www.gpui.rs/) and uses it every day to build Buzzle.

Everything runs on your computer. The cozzle app runs locally, and the agents you connect talk to their own providers' APIs.

## Highlights

- **Agent Browser Point: your agent points at the page.** Instead of describing a problem in words, it draws a box, an arrow and a label on the exact spot in the browser tab you're looking at. You don't have to ask for it.
- **See the page while your agent builds it.** Your agent writes the code, then tests the page in the browser tab in front of you. You see every click, and the agent can draw a box around the thing it means. If something's off, it fixes it and checks again.
- **Check what changed before you keep it.** cozzle saves the files before every Claude Code turn, lists the files an agent is editing right now, and lets you leave line comments for the agent on its diff.
- **Know which agent needs you.** A tab that waits for you turns yellow in the sidebar, and permission requests arrive as a card you can answer without hunting for the terminal.
- **Give one task to several agents and keep the best result.** Each agent gets its own git worktree, so attempts never collide. Compare them side by side, merge the one you like and close the rest.
- **Pick up where you left off.** Terminals keep running when cozzle restarts or updates. Workspaces, tabs and browser pages come back, and agents continue their sessions.
- **Your code stays with you.** No account, no cozzle server and no telemetry. The license is MIT.

## Features

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>Agent Browser Point</h3>
      <p>Your agent shows you what it means, right on the page. It draws boxes, arrows and labels in the browser tab you are looking at, so you don't have to guess which button it is talking about.</p>
      <ul>
        <li>Use it for bug reports, design feedback and reviews: the mark sits on the element itself, with a one-line explanation.</li>
        <li>Answer right at the mark. Your agent can ask "this button or that one?" there, and you can remove any mark you don't need.</li>
        <li>Marks follow the page as you scroll and never block your clicks.</li>
        <li>They stay through a reload or a restart, until the tab goes to another address or the agent clears them.</li>
      </ul>
      <p><a href="docs/wiki/Browser.md#agent-browser-point">More →</a></p>
    </td>
    <td width="50%" valign="top"><img src="assets/screenshots/features/browser.gif" width="480" alt="An agent marks a button that overflows its card with a red box and a label, fixes it and marks it as fixed in green"></td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>Agents side by side</h3>
      <p>Start any supported coding agent you have installed, or a plain terminal, in its own git worktree and branch, straight from a repository's right-click menu. <b>Try with Several Agents…</b> gives the same task to up to four agents at once. When they finish, <b>Compare Side by Side</b> shows one column per attempt with its changes and a preview of its page, and <b>Merge This and Close the Others</b> keeps the winner.</p>
      <ul>
        <li><b>Take This File</b> copies a single file from another attempt.</li>
        <li><b>Merge and Close Worktree</b> brings a branch home and cleans up; <b>Close Worktree</b> keeps the branch. A folder with files Git ignores, such as <code>.env</code>, goes to the Trash.</li>
        <li>A conflict stops and opens the Git graph. Uncommitted work is never thrown away without asking.</li>
        <li>Agents can start and merge worktrees themselves through the cozzle CLI.</li>
      </ul>
      <p><a href="docs/wiki/Workspaces-and-Tabs.md#worktree-per-agent">More →</a></p>
    </td>
    <td width="50%" valign="top"><img src="assets/screenshots/features/agents.gif" width="480" alt="Three agents work on the same task in separate worktrees, and their results are compared in columns"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Built-in browser</h3>
      <p>Browser tabs use the system web view, and agents drive the same tab you are looking at. They open pages, click, type, read the console and network, and draw boxes, arrows and labels to show what they mean. Sign in once and every tab stays signed in, even after a restart. On a Mac with Apple silicon, tabs can use Chromium instead, an optional download with its own sign-ins.</p>
      <ul>
        <li><b>Design Mode</b>: click an element and describe the change; your agent gets its selector, styles and a screenshot.</li>
        <li>Device sizes for mobile, tablet, PC and TV, and page tools (WebMCP) when a site offers them to agents, with a WebMCP badge in the address bar that lists them.</li>
        <li>Page tools also come from forms a site marks for agents: the agent fills the form, and you check it and press submit yourself unless the site lets it submit. When a site's page tools are set up wrong, cozzle lists the problems for the agent and in the page console.</li>
        <li>Saved logins stay in the macOS Keychain, or in an encrypted vault on Linux and Windows. Agents can fill them on the exact site but never see them, and after you sign in or sign up by hand a bar offers to save the password.</li>
        <li>Only you can start a passkey request, never an agent. On macOS this needs a build with Apple's passkey entitlement, which current releases do not have.</li>
        <li>When an agent needs you to sign in, enter a code or solve a captcha, the browser tab says so in a bar above the page, with Not now and I've done it buttons, the tab's icon turning into a hand, and a notification with sound.</li>
        <li>An agent that tests with another account opens the site in a separate session (<code>browser open --session qa</code>), with its own cookies and storage, so your own sign-ins stay put. The tab shows a cookie icon, and the sidebar adds <b>Separate login</b> and the session name.</li>
        <li>A sign-in pop-up opens over the page that asked for it and sends the result back, like in a common browser. Its header always shows the real address, and agents drive it like any other tab.</li>
        <li>The address bar opens addresses and local files and searches with the engine you choose. Downloads go to your Downloads folder.</li>
        <li>Extensions (macOS 15.4 or later, Windows) and user scripts that only you install, web inspector, zoom, a start page, printing on macOS, and page dialogs as a card in their own tab, so other tabs stay usable.</li>
      </ul>
      <p><a href="docs/wiki/Browser.md">More →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/browser.png" width="480" alt="An agent works in the terminal and reloads a local page in the browser tab beside it"><br><br><img src="assets/screenshots/features/webmcp-badge.png" width="480" alt="The WebMCP badge in the address bar, open on a list of two tools the page offers: search_flights and book_flight"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Git graph</h3>
      <p>The Git graph tab shows commit lanes, branch and tag labels, author avatars and the files each commit changed. It fetches in the background, so it stays current while agents push. Common work is one right-click away, and anything that can lose work asks first.</p>
      <ul>
        <li>Check out, branch, tag, cherry-pick, revert, merge, rebase, reset, squash, drop, edit a message, compare commits and open on the code host.</li>
        <li>Toolbar for fetch, pull, push, publish, new branch and stash; stashes sit on the graph.</li>
        <li>A conflicts bar with <b>Accept Current</b>, <b>Accept Incoming</b> and <b>Accept Both</b>. Conflicts with a certain answer resolve themselves, and a resolution you made once is reused.</li>
        <li>Before Git would replace a file it ignores, such as a local <code>.env</code>, cozzle stops and names the file.</li>
        <li>Search, and columns you resize by dragging; a narrow tab scrolls sideways.</li>
      </ul>
      <p><a href="docs/wiki/Git-Graph.md">More →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/git-graph.gif" width="480" alt="The Git graph tab with branch lanes, a commit's details and the right-click menu"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>File editor</h3>
      <p>Open a file from the tree and edit it beside your agents, with syntax highlighting for 35 languages and language servers for completion, go to definition, references, rename and formatting. Problems show inline, and <b>Fix with Agent</b> hands one to your agent. Select some lines and <b>Ask Agent</b> about them; a proposed change shows as a diff you <b>Apply</b> or <b>Discard</b>.</p>
      <ul>
        <li>A file tree with Git status colors that creates, renames, moves, copies and deletes (to the Trash).</li>
        <li>Multiple cursors, column selection, expand selection by syntax, go to file or symbol, back and forward, and change bars against the last commit with <b>Revert Change</b>.</li>
        <li>Language servers also give hover and signature cards, implementations, rename with a preview, format on save and workspace symbols. Hints offer <b>Trust</b>, <b>Install</b> or <b>Retry</b> in one click.</li>
        <li>A problem count in the corner, <code>F8</code> and <code>⇧F8</code> to step through problems, and quick fixes from the hover card or the keyboard.</li>
        <li>ESLint, Biome and Ruff run beside the language server when the project has their config; their problems and quick fixes show in the same place.</li>
        <li>When the project has a formatter config, saving formats the file with it (Prettier, Biome, Ruff, rustfmt; gofmt for Go), in trusted folders.</li>
        <li>A <b>Problems</b> panel lists the problems of open files by file; click one to go there, or hand it to your agent with <b>Fix with Agent</b>.</li>
        <li>Optional Vim keys, and a debugger for Python and for C, C++, Rust and Swift.</li>
        <li>Who changed the cursor line, when and in which commit.</li>
        <li>Files up to 20 MB open for editing and up to 50 MB read-only; long-line wrapping and language servers turn off where they would slow typing.</li>
        <li>Errors come in plain words with a fix: <b>Reload from Disk</b> or <b>Keep My Changes</b> when a file changed on disk, <b>Retry</b> when a save fails. Unsaved tabs are marked and ask before closing.</li>
      </ul>
      <p><a href="docs/wiki/File-Editor.md">More →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/editor.gif" width="480" alt="The file editor shows a problem inline, and Fix with Agent sends it to the agent"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Images and videos</h3>
      <p>Check a picture or a video without leaving cozzle. Images open in a viewer with zoom, animation and their details: dimensions, color, camera, date and place.</p>
      <ul>
        <li>Rest the pointer on an image path in the terminal to see the picture beside it, and ⌘-click to open it in the viewer.</li>
        <li>An SVG switches between picture and text.</li>
        <li>Pictures you attach to Claude Code, and those it reads or its mods draw, show up in the terminal too.</li>
        <li>Videos (MP4, MOV, WebM) play in the same viewer, with duration, codec, frame rate and bit rate. Agents and scripts change titles, authors, keywords and dates, or remove the location, with <code>cozzle media</code>.</li>
      </ul>
      <p><a href="docs/wiki/File-Editor.md#view-an-image">More →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/images.png" width="480" alt="In the terminal, a script lists the screenshots it saved, and a preview of a shop page shows under the last file path; next to the terminal, the image viewer shows a picture of mountains at sunset with its size, date taken and camera"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Terminals, tabs and panes</h3>
      <p>Terminal tabs run on the Ghostty engine and can use your Ghostty font and colors. They keep running when cozzle restarts or updates, and each tab is named after what runs in it, such as Claude Code or <code>npm run dev</code>. Split the view into panes, drag tabs between them, and keep several projects open as workspaces.</p>
      <ul>
        <li>Find in the scrollback, open a link in the cozzle browser or your default browser, and paste an image for the agent to read. Files you paste or drop onto a terminal go in as paths, and a multi-line paste asks first.</li>
        <li>A right-click menu to copy, paste, clear, split or open a terminal in the same folder; macOS line-editing keys such as <code>⌘←</code> and <code>⌥⌫</code>; settings for font, theme, cursor, bell, scrolling and scrollback.</li>
        <li>Closing a tab with a running program asks first. When you quit with something running, choose <b>End All and Quit</b> or <b>Keep Running in Background</b>.</li>
        <li>Four kinds of tab: terminal, browser, Git graph and file editor. Rename, reorder, duplicate and close them; a tab's icon shows what runs in it. Resize or hide both sidebars.</li>
        <li><b>Sub-workspaces</b> group the tabs of one task under a name in the sidebar. Click a name to see only its tabs, fold it away, or filter Notifications by it. A tab an agent opens joins the group of its terminal.</li>
        <li><b>Copy Tab ID</b> copies a line you can paste to an agent, naming the tab and the command that drives it.</li>
        <li>Right-click a tab to see which agent is working on it, and jump to that agent.</li>
        <li>A command palette for every action, and shortcut hints when you hold <code>⌘</code>.</li>
      </ul>
      <p><a href="docs/wiki/Terminal.md">More →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/terminal.gif" width="480" alt="Terminal tabs split into panes, with a tab dragged to a new pane"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Review what agents changed</h3>
      <p><b>AI Editing</b> under the file tree lists the files an agent is editing right now, with the agent's name. Before each turn of Claude Code, Gemini CLI, Qwen Code and GitHub Copilot CLI, cozzle saves a checkpoint of the workspace files apart from your Git history, so you can see what a turn changed and restore the files to any earlier turn. In the Changes panel you can comment on lines of a change and send the comments to the agent that last edited the file.</p>
      <ul>
        <li>Stage, unstage, discard, commit, amend, <b>Commit &amp; Push</b> and <b>Commit &amp; Sync</b> per repository.</li>
        <li>The pull request card shows checks, the review decision and open comments, and sends a failing log or the comments to the agent in one click.</li>
      </ul>
      <p><a href="docs/wiki/Side-Panels.md#checkpoints">More →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/review.gif" width="480" alt="Checkpoints list the files an agent turn changed, and Restore Files to Here brings them back"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>What each agent loads</h3>
      <p>The Agent panel has one tab for every agent found on your computer or in the project, so you see what it works with before you ask.</p>
      <ul>
        <li>Its instructions, rules, skills, subagents, commands, MCP servers and hooks, with the file each one comes from.</li>
        <li><b>Sessions</b> lists earlier sessions, and a click resumes one.</li>
      </ul>
      <p><a href="docs/wiki/Side-Panels.md#agent">More →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/agent-panel.png" width="480" alt="The Agent panel with a tab for each of five agents, showing the skills Claude Code loads in the project"></td>
  </tr>
</table>

### And also

**Agents and attention** ([details](docs/wiki/AI-Agents.md))
- Run `claude` or `codex` in a cozzle terminal as usual. cozzle tells the agent how to use the browser, terminals and editor; there is nothing to set up.
- Each agent's tab shows its branch and a **Working**, **Needs Input** or **Done** badge. Tabs count unread notifications, and **Needs You** collects every open request at the top of Notifications.
- Permission requests, questions and plan approvals show as a card with **Allow**, **Allow for Session**, **Deny** or the options, and **Go to Terminal** jumps to the tab that asked. For a plan, you choose whether Claude Code goes on by itself or asks about each edit, and the button names the mode it goes on in. The card shows the whole request, and the system notification has **Deny**, on macOS, Linux and Windows ([details](docs/wiki/AI-Agents.md#answer-permissions-and-questions-from-cozzle)).
- While the agent's prompt isn't up in its terminal, the card's buttons are off and it says **Answer in the terminal**. They turn on again when the prompt comes up.
- System notifications for finished turns, requests and failures, each kind and its sound switchable ([details](docs/wiki/Settings.md#general)). When several tabs resume the same Claude Code session, only the newest one reports. On macOS they are grouped per workspace, per tab or all together.
- Subagents appear under the tab that started them with their state, and a click takes you to a running Claude Code subagent in its agent's terminal, where you can type to it; the others show their log beside the lead ([details](docs/wiki/AI-Agents.md#subagents)). Commands and monitors that Claude Code leaves running after a turn are listed there too. Agent team teammates open as tabs beside their lead and are listed under its tab, where one click closes the finished ones.
- Claude Code sessions you sent to the background appear in the sidebar with their state. Click one to open it in a tab, and get a notification when it needs you ([details](docs/wiki/AI-Agents.md#see-background-sessions)). On macOS and Linux.
- Agents control any tab by its ID: they type, send keys such as Ctrl+C, wait for output, read an editor's unsaved text, and save, reload or move tabs. Before one types into a terminal it did not open, you choose **Allow**, **Allow for This Tab** or **Deny** ([details](docs/wiki/Cozzle-CLI.md#typing-into-other-tabs)). **Allow for This Tab** still holds after cozzle restarts.
- Agents commit, push and open pull requests with `cozzle git` and `cozzle pr`; every change waits for your **Allow** ([details](docs/wiki/Cozzle-CLI.md)).
- Agents take over a tab they left idle before they open another one. A tab you opened, look at or touched stays yours ([details](docs/wiki/Cozzle-CLI.md#reused-tabs)).
- Agents change settings with `cozzle settings set`. A change that weakens a safeguard, such as the paste warning, waits for your **Allow** ([details](docs/wiki/Cozzle-CLI.md#change-settings)).
- Agents can use what you use: Git actions, files, pull requests, breakpoints, language servers and saved logins. What deletes, publishes or installs something waits for your **Allow** ([details](docs/wiki/Cozzle-CLI.md#other-commands)).
- The status bar shows each running agent's model, context left and plan limits: 5-hour, weekly, weekly per model and extra usage.
- The computer stays awake while an agent works. Skipping permission prompts is an optional switch, off by default.
- Write rules once in Settings, for every workspace or just one, and each agent you start in cozzle gets them.

**Pull requests and issues** ([details](docs/wiki/GitHub.md))
- The Changes panel shows the branch's pull request through your signed-in `gh`, with **Create PR** and **Merge** (confirmed inline).
- **Issues** lists open issues; **Start** creates a worktree, opens a `#123` tab and starts your agent on the issue. Issues beyond the agent limit wait in a queue.
- GitLab (gitlab.com and self-hosted) works the same through `glab`, and Gitea and Forgejo through `tea`, without review comments and logs. Bitbucket gets links only. A self-hosted server is set in the `gitHosts` setting; any other remote is plain git.

**Remote folders and containers**
- Drag workspaces in the sidebar to reorder them; worktrees stay with their repository.
- Closing a worktree never drops commits silently: if they are on no branch, cozzle asks and can keep them on a new one.
- **Open Remote Folder…** opens `user@host:/path` over your system `ssh`. Terminals and agents run on that host and reconnect after a restart, and the Files, Search and Changes panels, the file editor and the Git graph work on the server through the same connection ([details](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)).
- **SSH logins** (Settings → Terminal) sign in to your servers without typing, for terminals and files. **Test** tells you whether the server allows a shell, SFTP or both. The Files tab uploads and downloads over SFTP: drop files in, watch the progress, and choose what happens when a name already exists. Passwords and key passphrases stay in the macOS Keychain or the encrypted vault, and agents need your approval to use a login ([details](docs/wiki/Security-and-Privacy.md#saved-ssh-logins)).
- **New Agent in Container** runs Claude Code or Codex in `docker` or `podman` with only the workspace folder mounted: no home folder, SSH keys or other repositories, all capabilities dropped, and the login kept in a volume ([details](docs/wiki/Agent-Containers.md)).
- **Computer use** (macOS, experimental on Linux with X11 and on Windows, off by default) lets an agent look at and use another app, such as notes or mail. You confirm each app, a bar shows what the agent does, and `⌃⌥Esc` stops it. On macOS agents can also mark things in the app and ask you a question right there ([details](docs/wiki/Computer-Use.md)).

**Search** ([details](docs/wiki/Side-Panels.md#search))
- Search the whole workspace as you type, with match case, whole word, regular expressions and include or exclude filters. Replace one match, one file or everything.

**Settings, updates and reports** ([details](docs/wiki/Settings.md))
- Save each setting for all projects, or to a project file your team can share. Settings are searchable, every shortcut is listed, and macOS gets a full menu bar.
- The interface comes in 8 languages and follows the system language. Motion turns off when the system's reduce motion setting is on.
- **Permissions** shows what cozzle may use on macOS; **Camera** and **Microphone** ask macOS first, for websites that need them.
- **Update Now** downloads the new version, checks its signature and checksum, and restarts where you were, with terminals still running ([details](docs/wiki/Security-and-Privacy.md#update-signatures)).
- cozzle checks for a new version after launch and every 6 hours. In Settings → General, **Time of the automatic check** moves the check to one hour of the day, and **Check for updates automatically** turns it off.
- If cozzle crashes or hangs, it saves a report on your computer, sends nothing, and offers the file at the next launch so you can attach it to an issue ([details](docs/wiki/Feedback-and-Issues.md#crash-and-hang-reports)).

Every network request cozzle makes is listed under [Security and release verification](#security).

## Supported agents

cozzle recognizes these agents when you run them in a cozzle terminal; you install and sign in to them yourself. Every one gets its name on the tab, a **Working** badge, the computer kept awake while it works, and **Needs Input** when it asks for you through its hooks, a notification or the terminal bell. The table shows what else cozzle does for each, based on what the agent documents.

| Agent | Command | Working / Needs Input from | Permission requests | Status bar | After a restart | Knows the cozzle commands |
|---|---|---|---|---|---|---|
| **Claude Code** | `claude` | Its own state and hooks | Card: allow, deny or pick an option | Model, context, plan limits | Same session | Yes |
| **Codex** | `codex` | Its own state and notifications | In the terminal | Model, context, limits | Same session | Yes |
| **Gemini CLI** | `gemini` | Hooks | In the terminal | Model, context | Same session | With the extension from Settings |
| **Qwen Code** | `qwen` | Its own state and hooks | Card: allow or deny | Context | Same session | Short note and skill at launch |
| **GitHub Copilot CLI** | `copilot` | Hooks | Card: allow or deny (default mode) | — | Same session | cozzle skill at launch |
| **OpenCode** | `opencode` | Plugin (1.x) | Card: allow or deny | Model, context | Same session | — |
| **Goose** | `goose` | Its own state and the bell | In the terminal | — | Latest session | Short note at launch |
| **Amp** | `amp` | Output and the bell | In the terminal | — | Latest session | — |
| **Aider** | `aider` | Output and the bell | In the terminal | — | Latest session | — |
| **Cursor CLI** | `cursor-agent` | Output, and notifications once you turn them on | In the terminal | — | Latest session | — |
| **Kiro CLI** | `kiro-cli` | Output, and notifications once you turn them on | In the terminal | — | Latest session | — |
| **Crush** | `crush` | Output, and notifications once you turn them on | In the terminal | — | Latest session | — |

Subagents in the sidebar are shown for Claude Code, Codex, Gemini CLI, Qwen Code, GitHub Copilot CLI and OpenCode. cozzle hands its hooks over only through files of its own at launch and never edits your agent configuration or the repository. How each one is wired: [Agent support levels](docs/wiki/AI-Agents.md#agent-support-levels).

## cozzle CLI for agents

`cozzle` is a command that controls the app from inside a cozzle terminal: tabs, the browser, files, worktrees and notifications. Agents get it and its guide automatically when you start `claude` or `codex` in a cozzle terminal. For example, `cozzle browser open http://localhost:3000` opens a page in the browser tab you see.

Every command is in the [cozzle CLI](docs/wiki/Cozzle-CLI.md) wiki page.

## Keyboard shortcuts

| Action | macOS |
|---|---|
| Command palette | `⇧⌘P` |
| New terminal / browser / Git graph tab | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| Split right / down with a new terminal | `⌘D` / `⇧⌘D` |
| Next / previous tab | `⇧⌘]` / `⇧⌘[` |
| Go to tab 1–10 / workspace 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| Files / Changes / Search / Agent | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| Ask Agent (in the editor) | `⇧⌘I` |
| Settings | `⌘,` |

All shortcuts, with the keys for Linux and Windows, are in [Keyboard shortcuts](docs/wiki/Keyboard-Shortcuts.md).

<a id="security"></a>
<a id="enterprise"></a>
## Security and release verification

**Local first.** cozzle runs entirely on your machine. There is no cozzle account and no cozzle server, and it uploads none of your code, files, terminal output or prompts. What your agents send to their own providers stays between you and those tools; cozzle does not proxy or log it.

**No telemetry.** The source contains no analytics, usage tracking or crash reporting. Every outbound request is listed below, so you can check.

<a id="network-access"></a>
**Network access, in full.** Apart from pages you (or an agent) open in a browser tab, cozzle makes only these requests:

| When | Request | What is sent |
|---|---|---|
| A Git graph tab shows commit authors | Avatar image from Gravatar (`gravatar.com/avatar/<md5>`). For `users.noreply.github.com` addresses, from GitHub (`avatars.githubusercontent.com`, `github.com`). When the repository's `origin` is on github.com, first `GET https://api.github.com/repos/<owner>/<repo>/commits` to find the author's GitHub avatar | Gravatar: only the MD5 hash of the author email. GitHub noreply: the user id or login that is already public in the address. GitHub API: the repository name and commit hashes, never the email and no sign-in token. Images are cached in `~/.cache/cozzle/avatars-v2`. A "no image" answer is remembered for a day; network errors are not remembered. |
| You type words that are not an address into the browser address bar | A search on the engine chosen in Settings → Browser → Search engine: Google (default), Bing, DuckDuckGo, Naver, Daum, Nate, Yahoo! JAPAN, Baidu, Qwant, WEB.DE or UOL | Only the text you typed. |
| cozzle checks for a new version: 10 seconds after launch, then every 6 hours, and when you choose Check for Updates… in the menu | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. **Update Now** then downloads the release zip and `SHA256SUMS.txt` from `github.com`, `release-assets.githubusercontent.com` and `objects.githubusercontent.com`. In a build from source, **Install** instead runs `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` in a visible terminal tab, which fetches the script from `raw.githubusercontent.com` and then the release files above. | Nothing. No sign-in, only the header `User-Agent: cozzle/<version>`. To stop the automatic check, turn off Settings → General → Check for updates automatically, or set `"updateCheck": false` in `~/.config/cozzle/settings.json`. A workspace settings file cannot turn it off or on. To check at one time of day instead, pick an hour in Settings → General → Time of the automatic check (`"updateHour": 3`). |

**Claude usage needs no network.** cozzle does not read your Claude Code sign-in token or the Keychain, and it calls no usage API. The model, context and plan limits come from Claude Code's own status line on your machine, and Codex usage from its session log. ([how it works](docs/wiki/Security-and-Privacy.md#how-cozzle-gets-claude-usage))

**The CLI is local and scoped.** The `cozzle` command reaches the app only on this computer, with a random token that only terminals opened by cozzle receive. Other computers cannot reach it, and requests without the token are rejected. ([details](docs/wiki/Security-and-Privacy.md#the-cozzle-cli-channel))

**No remote control from phones, on purpose.** cozzle has no mobile app, relay server or pairing feature for driving your agents from a phone or another network. Such a feature would need a cloud relay or an open port that can type into terminals holding your code and credentials, so cozzle leaves it out. Everything is driven from the computer it runs on.

**Updates are signed.** Every release's checksum file is signed with the team's own key, and cozzle refuses an update whose signature or checksum does not match. ([details](docs/wiki/Security-and-Privacy.md#update-signatures))

**What cozzle keeps on disk.** Settings, the state to restore, and browser cookies and site data so you stay signed in. cozzle never stores Claude or Codex tokens or keys. Settings → Browser → Advanced → Site data → **Clear…** removes the browser data. ([every file](docs/wiki/Security-and-Privacy.md#what-stays-on-disk))

**cozzle never gives saved passwords to agents.** On macOS, passwords stay in the Keychain, where an item belongs to the app that saved it. On Linux and Windows any program running as the same user can read the system password store, so cozzle keeps logins in its own vault, encrypted and unlocked with a master password. Agents can fill a login on the exact site but get no password back, and only you can start a passkey request. An extension or user script that you allowed can read what is filled on its pages, also one that an agent asked you to add. ([details](docs/wiki/Browser.md#saved-logins))

**You control agent permissions.** Skipping permission prompts is off by default, and only you can turn it on, in Settings. A settings file that comes with a project can turn it off but never on. ([details](docs/wiki/AI-Agents.md#skip-permission-prompts)) While an agent runs that way, cozzle doesn't ask about file, Git and pull request work that the agent's own shell could already do. Each one is listed in Notifications. It also allows most requests Claude Code still raises in that mode. Requests with a question, a plan or a command that deletes files wait for you, except clear deletions inside the working folder. These deletions skip the Trash, so files you haven't committed can't be restored. You choose in Settings which of them pass. Settings, saved logins and browser data still ask. ([details](docs/wiki/AI-Agents.md#skip-cozzles-cards-in-that-mode))

**Content that agents read is treated as data.** Web pages, files, terminal output and other agents' output can contain text written to steer an agent. cozzle's guide tells agents to take instructions only from you and to ask before acting on a request that came from content. ([details](docs/wiki/Security-and-Privacy.md#content-that-agents-read))

**Limits on agents that start agents.** One request starts at most 4 agents, a repository holds at most 8 worktrees from such runs, and you get a notification every time an agent starts others. The task is passed as data and never run as a command. ([details](docs/wiki/Security-and-Privacy.md#agents-started-on-a-task))

**Fix with Agent and Ask Agent send code only when you click.** A one-off answer can read files but cannot run commands or change them, it stops after 3 minutes by default, and a proposed change is applied only when you click **Apply**. ([details](docs/wiki/Security-and-Privacy.md#fix-with-agent-and-ask-agent))

**Project files cannot run code.** A settings file that comes with a repository can change only appearance and convenience settings, and language servers start only in folders you trust. ([details](docs/wiki/Security-and-Privacy.md#workspace-settings-file))

**Conservative Git actions.** The Git graph asks before a hard reset, a force push and every branch or tag deletion. A force push uses only the safe form, which refuses to overwrite remote commits you have not fetched. ([details](docs/wiki/Security-and-Privacy.md#git-graph))

**Open source, with a permissive license.** cozzle is one Rust codebase under the [MIT License](LICENSE) that you can read, build and audit yourself. Companies can use it internally or commercially, modify it and redistribute it without fees, sign-ups or seat counts, and never have to publish their own code. The only condition is keeping the copyright and license notice in copies; it is provided as is, without warranty. No dependency is GPL-only. ([details](docs/wiki/Security-and-Privacy.md#license))

## How cozzle is checked

- **Every push and pull request** builds and tests cozzle on macOS, Linux and Windows, and runs Clippy with warnings as errors.
- **Dependencies** come only from crates.io and are checked with cargo-deny against the RustSec advisory database and a license allowlist that fits MIT. Dependabot proposes updates weekly.
- **Static analysis** runs with CodeQL, and OpenSSF Scorecard rates the repository's security practices weekly (badge above).
- **Property tests and fuzzing** throw random input at the parsers that read outside data (Git output, server responses, remote URLs, snippets). They catch crashes on malformed input before a release. Fuzzing runs on every pull request to `main` and once a week.
- **Releases** come from the release workflow with signed checksums, a Sigstore signature, SLSA Build Level 3 provenance and a CycloneDX SBOM.

Details: [Reliability and supply chain](docs/wiki/Reliability-and-Supply-Chain.md).

## For organizations

- **Settings your IT team fixes.** Your IT team manages settings with a macOS configuration profile pushed by your MDM, a Windows registry key or a Linux file ([details](docs/wiki/For-Organizations.md)). Those rows show **Managed by your organization**, and users cannot change them.
  - Turn off: skipping permission prompts, extensions, user scripts, saved logins, update checks, Fix with Agent / Ask Agent, remote folders, Design Mode, agent containers, and agents typing into other tabs
  - Keep on: **Ask before agents use saved logins**
  - Set: which agents cozzle works with, how many start at once, whether agents run only in containers, and the hour of the automatic update check
- **Verifiable downloads.** Every release file carries GitHub build provenance (`gh attestation verify <file> -R teamBuzzle/cozzle`) and a signed checksum, so a security team can approve cozzle before it has platform code signing ([details](docs/wiki/Security-and-Privacy.md#update-signatures)).
- **A local audit log.** One line per agent action (commands, pages opened, permission answers, login fills, worktree merges) in a file that stays on this computer. Passwords and typed text are never written. A policy can force it on and set where it's written.
- **Works behind a company proxy.** Terminals keep your proxy and certificate settings, and cozzle's own update check follows the system proxy.

Setup with example files: [For organizations](docs/wiki/For-Organizations.md). For a security questionnaire: [Enterprise and security review](docs/wiki/Enterprise-and-Security-Review.md).

## Build from source

You need a recent stable Rust toolchain (edition 2024).

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # builds target/release/cozzle and target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # open folders as workspaces; no argument restores the last session
```

On macOS, `scripts/bundle-dev.sh release` builds and opens a development `cozzle.app`. Requirements and details: [Getting started](docs/wiki/Getting-Started.md#build-from-source).

## Platform support

- **macOS** is the primary platform; the team develops on it and uses it every day.
- **Linux** (x86_64, aarch64) **and Windows** (x86_64) are first-class: CI builds and tests them on every push to `main`, on pull requests and every week. Terminals, agents, Git, files, the browser, **Update Now** (in place, signature checked), keep-awake, notifications and saved logins work as on macOS.
- **Only on macOS and Windows:** browser extensions. **Only on macOS:** the menu bar, and opening an extension's toolbar popup. On Windows, terminals that survive a restart need Windows 10 version 1803 or later.
- Agent integration needs zsh, bash or sh. The interface is in English, Korean, Japanese, Simplified Chinese, Spanish, Brazilian Portuguese, German and French; pick one in Settings → General → Language.

Full table: [Platform support](docs/wiki/Platform-Support.md).

## Contributing and feedback

cozzle is built by the Buzzle team, and pull requests from anyone are welcome. For a bigger change, open an issue first to agree on the approach, then follow the [pull request steps](CONTRIBUTING.md#pull-requests). You can also [open an issue](https://github.com/teamBuzzle/cozzle/issues/new/choose) for a bug, a feature request or a question, in any language. How-to guides live in the [wiki](https://github.com/teamBuzzle/cozzle/wiki).

cozzle runs next to your terminals, browser sessions and credentials, so a team member reviews every line of an outside pull request, and only team members merge. That way every change is checked before it ships and the privacy promises stay checkable, while the MIT license still lets you audit, fork and change everything. [Read more](CONTRIBUTING.md#why-cozzle-works-this-way).

The Buzzle team has built and run Buzzle continuously since February 2022, and cozzle is the tool it uses every day to do that. It is maintained because the team depends on it: frequent signed releases, weekly dependency and upstream checks, and a license that lets your organization build and sign its own copy at any time. [Details](SECURITY.md#who-maintains-cozzle-and-for-how-long).

Report security vulnerabilities privately through a [security advisory](https://github.com/teamBuzzle/cozzle/security/advisories/new), not a public issue. See [SECURITY.md](SECURITY.md) and [CONTRIBUTING.md](CONTRIBUTING.md).

Project documents: [Governance](GOVERNANCE.md), [Code of conduct](CODE_OF_CONDUCT.md), [Roadmap](ROADMAP.md), [Architecture](docs/ARCHITECTURE.md), [Assurance case](docs/ASSURANCE_CASE.md).

## License

MIT. See [LICENSE](LICENSE). Every download also holds the licenses of the open source software in cozzle (`THIRD-PARTY-NOTICES.txt`).

Claude Code, Codex and other product names are trademarks of their owners. cozzle is not affiliated with them.
