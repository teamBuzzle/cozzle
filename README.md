**English** | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="cozzle icon"></p>

# cozzle

cozzle is an Agentic Development Environment (ADE): one native window where you and your coding agents (Claude Code and Codex) share terminals, a browser, Git history and files. It is built by team Buzzle in Rust with [gpui](https://www.gpui.rs/).

<p align="center"><img src="assets/screenshots/agent-demo.gif" alt="An agent marks an overflowing button on the page, fixes it and checks it"></p>

## Highlights

- **Agents use the browser you see.** Claude Code and Codex open pages, click, fill forms, read the console and network, and draw boxes and labels on the page, all in the browser tab in front of you.
- **One git worktree per agent.** Start Claude Code, Codex or a terminal in its own worktree from the sidebar, then bring the work back with **Merge and Close Worktree**. Agents do the same with `cozzle worktree`.
- **Made for running several agents.** Split the view into panes. A tab whose agent waits for you gets a yellow border, tabs show unread counts, and **Needs You** sits at the top of Notifications.
- **Answer permission prompts without finding the terminal.** Claude Code's permission requests and questions show as a card; click **Allow**, **Deny** or an option, or use the buttons in the system notification.
- **Sessions come back.** Reopen cozzle and your workspaces, tabs, panes and browser addresses return, and agents continue where they left off (`claude --resume`, `codex resume`). Quit with **Keep Running in Background** and the terminals keep running.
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

Linux (x86_64 and aarch64; glibc 2.39 or later, such as Ubuntu 24.04, with WebKitGTK 4.1): the same command puts `cozzle` and `cozzle-cli` in `~/.local/bin` and a menu entry in `~/.local/share/applications`. Run it again to update; on Linux the update card offers **Download** for the new `.tar.gz`.

Windows (x86_64): download `cozzle-<version>-windows-x86_64.zip` from [Releases](https://github.com/teamBuzzle/cozzle/releases), unzip it and run `cozzle.exe`. The binaries are not code-signed, so SmartScreen may warn on first launch (More info → Run anyway).

## Features

**Parallel agents** ([details](docs/wiki/Workspaces-and-Tabs.md))
- Open several project folders as workspaces. Each workspace has its own tabs: terminal, browser, Git graph and file editor.
- One git worktree per agent: right-click a repository workspace → **New Worktree: Claude Code**, **New Worktree: Codex** or **New Worktree: Terminal**. The worktree opens as a workspace under its repository and shows its branch and uncommitted changes. **Merge and Close Worktree** merges the branch into the repository's current branch, removes the worktree and deletes the branch; it never forces, and on conflicts it stops and opens the Git graph. Agents use `cozzle worktree new|list|merge|remove`.
- Split view: each workspace's center is a set of panes, each with its own tab bar. `⌘D` / `⇧⌘D` open a terminal to the right or below, `⌥⌘←` / `⌥⌘→` move between panes, `⌘\` splits or joins the view, and dragging a tab to the edge of a pane splits it there.
- Command palette (`⇧⌘P`) runs any action by name.

**Agents and attention** ([details](docs/wiki/AI-Agents.md))
- When you run `claude` or `codex` in a cozzle terminal (zsh, bash or sh), cozzle passes the cozzle CLI guide to the agent (a short note plus a `cozzle` skill plugin via `--plugin-dir` for Claude Code; a short `developer_instructions` note for Codex, with the skill installable in Settings), so the agent knows it can drive the browser, terminals and editor. Subcommands such as `claude mcp` or `codex login` are left untouched.
- Each agent's tab row in the sidebar shows its branch and state: **Working**, **Needs Input** or **Done**. A tab that waits for you has a yellow border until you look at it.
- Notifications: a finished Claude Code turn (with the first line of its last reply), permission requests, terminal notifications and `cozzle notify` from agents. They also go out as system notifications for tabs you are not looking at. Each tab shows its unread count, and **Needs You** lists open requests at the top.
- Permission card: when Claude Code asks for a permission, a question or a plan approval, a card shows the command, file or options. **Allow**, **Allow for Session**, **Deny** or an option is answered in that terminal for you. On macOS the notification itself has **Allow** and **Deny**.
- Subagents and agent teams: subagents (Claude Code's Agent tool, Codex `spawn_agent`) are listed under the tab that started them; click one to open its live, read-only log in a pane beside the lead. Agent team teammates open as terminal tabs beside the lead instead of tmux panes.
- Status bar shows each running agent's model, remaining context and plan limits (5-hour, weekly, per-model weekly and extra usage).
- Agent panel shows the workspace's Claude Code and Codex setup (CLAUDE.md, AGENTS.md, skills, rules, commands, agents, MCP servers, plugins) and, in its Sessions tab, recent sessions to resume.
- Other terminal agents (Gemini CLI, GitHub Copilot CLI, Qwen Code, Goose, Amp, Cursor CLI, Kiro CLI, Aider, Crush, OpenCode) get their tab name, Working and Needs Input from their own notifications or bell, and session restore where they document one ([details](docs/wiki/AI-Agents.md#other-terminal-agents)).
- Session restore: quit and reopen cozzle and your workspaces, tabs, panes and browser addresses come back, and agent sessions that were running continue (`claude --resume`, `codex resume`).
- Keep awake: while an agent is working, cozzle stops the machine from sleeping (`caffeinate` on macOS, `systemd-inhibit` on Linux). Can be turned off.
- Skip permission prompts: a toggle that starts Claude Code with `--permission-mode bypassPermissions` and Codex with `--dangerously-bypass-approvals-and-sandbox`. **It is off by default**; turn it on in Settings. It applies only to commands you type in a terminal (see [Why enterprises can trust cozzle](#enterprise)).

**Terminal** ([details](docs/wiki/Terminal.md))
- Terminal tabs run on the Ghostty terminal engine (via `gpui-cn`) and can use your Ghostty font and colors.
- Terminals run in a small background host, so shells and agents keep running when cozzle restarts for an update. When you quit while agents work, cozzle asks: **End All and Quit** or **Keep Running in Background**.
- Find in the terminal (`⌘F`), adjustable font size, and macOS line-editing keys (`⌘←`, `⌘→`, `⌘⌫`, `⌥←`, `⌥→`, `⌥⌫`) mapped to what the shell understands.

**Browser** ([details](docs/wiki/Browser.md))
- Browser tabs use the operating system's web view (WKWebView on macOS). Sign in once and every tab stays signed in.
- The address bar opens web addresses, local files (`/path`, `~/path`, `file:///…`) and searches on the engine you choose in Settings.
- Viewport presets: fit, mobile 390×844, tablet 820×1180, PC 1440×900, TV 1920×1080.
- Web inspector, plus console, network, storage, cookie and performance readouts that agents can query.
- Agents can draw boxes, highlights, arrows and labels on top of the page to show you what they mean. Drawings do not block clicks and follow scrolling.
- Saved logins keep passwords in the macOS Keychain; agents can fill them on the exact site but never see them. Extensions (macOS 15.4 or later) and user scripts are installed only by you.

**Git** ([details](docs/wiki/Git-Graph.md))
- Git graph tab: commit lanes, branch and tag columns, search and commit details. A toolbar for fetch, pull, push, branch and stash, and right-click menus to check out, create branches and tags, cherry-pick, revert, merge, rebase, squash, drop, edit messages and compare commits.
- Conflicts: a bar shows the operation and conflicted files, with **Accept Current**, **Accept Incoming**, **Accept Both** per file or per conflict. Destructive operations (hard reset, force push, deleting a branch or tag) ask before they run.
- Source Control panel: changes per repository, stage, unstage and discard, commit (`⌘↩`), Commit & Push, Commit & Sync and amend.
- Author avatars in the graph (see [Network access](#network-access) for exactly what is sent).

**Files and search** ([details](docs/wiki/Side-Panels.md))
- File tree with Git status, and a right-click menu to create, rename, move, copy and delete (to the Trash) inside the workspace.
- **AI Editing** under the tree lists the files Claude Code or Codex just edited.
- Editor tabs with syntax highlighting for Rust, TypeScript/TSX, JavaScript, Python, Go, HTML, CSS, JSON, TOML, YAML, Markdown and Bash, and language servers (completion, go to definition, error marks) in folders you trust. Save with `⌘S`.
- Search panel: case, whole word and regular expression, include and exclude globs, and replace across the workspace (tracked and untracked files, also outside Git).

**Privacy**: everything runs on your machine, with no telemetry. Every network request cozzle makes is listed in [Why enterprises can trust cozzle](#enterprise).

**Parallel agents with worktrees**
- Right-click a repository and choose **Try with Several Agents…** (or run `cozzle worktree new --agent claude --count 3 --prompt "<task>"`): each agent gets its own git worktree and branch and starts on the same task.
- **Compare Side by Side** shows one column per worktree with its changes since the base branch and a preview of its dev server; **Take This File** copies one file across.
- **Merge This and Close the Others** keeps the winner. Up to 4 agents per run and 8 per repository; nothing is forced.

## cozzle CLI for agents

Inside a cozzle terminal, the `cozzle` command controls the app. Agents get the full guide automatically ([`src/agent_guide.md`](src/agent_guide.md)); you can print it with `cozzle guide`.

```sh
cozzle browser open http://localhost:3000   # open in the shared browser tab, wait for load
cozzle browser snapshot                     # clickable elements with refs (e1, e2, ...)
cozzle browser click e3
cozzle browser fill e5 "hello@example.com"
cozzle browser draw box e7 --label "This button overflows"
cozzle browser console                      # console output and JS errors
cozzle tab new terminal --name dev --run "pnpm dev"
cozzle tab read 4 --lines 40
cozzle open src/main.rs --line 42           # show a file in an editor tab
cozzle notify "Done" "Tests pass"
```

Output is [TOON](https://github.com/toon-format/toon), a compact JSON notation that saves tokens. Errors go to stderr with exit code 1. For example, `cozzle tab list` prints:

```
[2]{id,workspace,kind,title,cwd,active}:
  3,1,terminal,zsh,/Users/me/app,true
  4,1,browser,"localhost:3000",/Users/me/app,false
```

## Keyboard shortcuts

| Action | macOS |
|---|---|
| Command palette | `⇧⌘P` |
| New terminal / browser / Git graph tab | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| Close / rename tab | `⌘W` / `F2` |
| Split right / down with a new terminal | `⌘D` / `⇧⌘D` |
| Split or join view / previous or next pane | `⌘\` / `⌥⌘←`, `⌥⌘→` |
| Next / previous tab | `⇧⌘]` / `⇧⌘[` (also `⌃⇥` / `⌃⇧⇥`) |
| Go to tab 1–10 / workspace 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| New / close workspace | `⌘N` / `⇧⌘W` |
| Toggle left sidebar / right panel | `⌘B` / `⌥⌘B` |
| Files / Source Control / Search / Agent | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| Notifications / clear all | `⇧⌘N` / `⌥⌘K` |
| Settings | `⌘,` |
| Commit / push | `⌘↩` / `⌥⌘P` |
| Browser: address bar / reload / back / forward | `⌘L` / `⌘R` / `⌘[` / `⌘]` |
| Browser: cycle viewport size | `⇧⌘M` |
| Save file | `⌘S` |
| Find in terminal / next or previous search result | `⌘F` / `F4`, `⇧F4` |

Duplicate Tab is in the command palette.

On Linux and Windows, `⌘` becomes `Ctrl`, and letter keys get an extra modifier so shell keys such as `Ctrl+W` and `Ctrl+L` keep working. The Settings panel shows the exact keys for your system.

<a id="enterprise"></a>
## Why enterprises can trust cozzle

**Local first.** cozzle runs entirely on your machine. It has no cozzle account, no cozzle server, and it does not upload your code, files, terminal output or prompts anywhere. What your agents send to their own providers is between you and those tools; cozzle does not proxy or log it.

**No telemetry.** cozzle's source contains no analytics, usage tracking or crash reporting. You can check this yourself: every outbound request is listed below.

<a id="network-access"></a>
**Network access, in full.** Apart from pages you (or an agent) open in a browser tab, cozzle makes only these requests:

| When | Request | What is sent |
|---|---|---|
| A Git graph tab shows commit authors | Avatar image from Gravatar (`gravatar.com/avatar/<md5>`). For `users.noreply.github.com` addresses, from GitHub (`avatars.githubusercontent.com`, `github.com`). When the repository's `origin` is on github.com, first `GET https://api.github.com/repos/<owner>/<repo>/commits` to find the author's GitHub avatar | Gravatar: only the MD5 hash of the author email. GitHub noreply: the user id or login that is already public in the address. GitHub API: the repository name and commit hashes, never the email and no sign-in token. Images are cached in `~/.cache/cozzle/avatars`. A "no image" answer is remembered for a day; network errors are not remembered. |
| You type words that are not an address into the browser address bar | A search on the engine chosen in Settings → Browser → Search engine: Google (default), Bing, DuckDuckGo, Naver, Daum, Nate, Yahoo! JAPAN, Baidu, Qwant, WEB.DE or UOL | Only the text you typed. |
| cozzle checks for a new version: 10 seconds after launch, then every 6 hours, and when you choose Check for Updates… in the menu | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. **Update Now** then downloads the release zip and `SHA256SUMS.txt` from `github.com`, `release-assets.githubusercontent.com` and `objects.githubusercontent.com`. In a build from source, **Install** instead runs `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` in a visible terminal tab, which fetches the script from `raw.githubusercontent.com` and then the release files above. | Nothing. No sign-in, only the header `User-Agent: cozzle/<version>`. To stop the automatic check, turn off Settings → General → Check for updates automatically, or set `"updateCheck": false` in `~/.config/cozzle/settings.json`. A workspace settings file cannot turn it off or on. |

**Claude usage needs no network.** cozzle does not read your Claude Code sign-in token or the Keychain, and it does not call any usage API. When you run `claude` in a cozzle terminal, cozzle adds `--settings` that sets the status line command to `cozzle-cli statusline`. That command saves the status line JSON from Claude Code (model, context, plan limits) to `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/<session_id>.json` (mode 0600; files older than 7 days are deleted). Then it runs your own status line command, but only one set in managed policy or in your `~/.claude/settings.json`, never one from a project's `.claude/settings*.json`. Codex usage is read from the Codex session log.

**The CLI is local and scoped.** On launch cozzle listens on `127.0.0.1` only, on a random free port, and creates a random 48-character token from the OS random source. The address and token are given only to terminals that cozzle opens, through environment variables. Requests without the right token are rejected, and request size is capped. The `cozzle` link lives in a per-user directory with `0700` permissions, not a shared temp folder.

**What cozzle keeps on disk.** Settings and the restore state live in `~/.config/cozzle/` (`settings.json`, `session.json`, installed extensions and user scripts). cozzle never writes your Claude or Codex tokens or keys. Saved browser logins keep only the site, user name and note in `~/.config/cozzle/logins.json`; their passwords and two-factor secrets go only into the macOS Keychain, as cozzle's own items with the service name `Cozzle Browser Login`. Like any browser, the browser tab keeps site cookies and data so you stay signed in: in the operating system's web view store, plus session-only cookies in `~/.config/cozzle/browser-session-cookies.plist` (readable only by you, mode 600). Settings → Browser → Advanced → Site data → "Clear…" removes both. Avatar images are cached in `~/.cache/cozzle/avatars`.

**You control agent permissions.** Skipping permission prompts is off by default. To skip approvals, turn on the switch in Settings, or set `"bypassPermissions": true` in `~/.config/cozzle/settings.json`. It applies from the next Claude Code or Codex start, and only to commands typed in a terminal (not to `claude -p` or `codex exec` that an agent runs). Flags you pass yourself always win.

**Conservative Git actions.** The Git graph asks before a hard reset, a force push and every branch or tag deletion. Force push uses only `--force-with-lease`, and deleting a branch that is not merged warns that its commits will be lost. Branch, tag or entered names that start with `-` are refused, so they cannot be read by Git as options.

**Open source, auditable.** cozzle is MIT licensed. The whole app is a single Rust codebase you can read, build and audit yourself.

**Permissive license, no strings for business use.** cozzle is released under the [MIT License](LICENSE). Companies can use it internally or commercially, modify it, and redistribute it without fees, sign-ups or seat counts. There is no copyleft: using cozzle, or changing it for your team, never requires you to publish your own code. The only condition is keeping the copyright and license notice in copies of cozzle itself. As with any MIT software, it is provided as is, without warranty. Third-party Rust dependencies are under permissive licenses (MIT, Apache-2.0, BSD, ISC, Zlib and similar); a few use MPL-2.0, which only applies to changes made to those files, and none are GPL-only. You can list them with `cargo metadata`.

## Build from source

Requires a recent stable Rust toolchain (edition 2024).

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # builds target/release/cozzle and target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # open folders as workspaces; no argument restores the last session
```

On macOS, run cozzle as an app bundle for day-to-day development:

```sh
scripts/bundle-dev.sh release                # builds, makes target/release/cozzle.app, ad-hoc signs it and opens it
scripts/bundle-dev.sh                        # same for a debug build (target/debug/cozzle.app)
```

The script assembles the bundle exactly like the release workflow (both binaries, icon, `Info.plist`, `en`/`ko` localizations) and signs it ad-hoc with `assets/macos/cozzle.entitlements`. Run as a bare binary (`cargo run`, `target/*/cozzle`), macOS shows permission prompts, the Full Disk Access list and file dialogs without the cozzle name, icon or your system language, and cozzle keeps alerts in its own notification list instead of sending system notifications. The `cozzle` CLI works in cozzle terminals because the bundle carries `cozzle-cli` next to the app binary.

Set `COZZLE_BUNDLE_NO_OPEN=1` to only build the bundle. Re-signing changes the ad-hoc signature, so macOS may ask for permissions again after a rebuild. An ad-hoc signed bundle sends notifications through the older macOS notification API; turn them on under System Settings → Notifications → cozzle when macOS asks.

## Platform support

- **macOS**: the primary platform. cozzle is developed and used daily on macOS.
- **Linux and Windows**: releases include a Linux tarball (x86_64, aarch64) and a Windows zip (x86_64), but these builds are not regularly tested yet, and some features are macOS-only (for example filling saved browser logins and replacing the app in place on update). Agent integration requires zsh, bash or sh.
- The interface is available in English, Korean, Japanese, Simplified Chinese, Spanish, Brazilian Portuguese, German and French. Choose it in Settings → General → Language; by default it follows the system language.

## Contributing / Feedback

cozzle is built by the Buzzle team, and pull requests from outside the team are not accepted (they are closed automatically). Issues are the way to help: [open one](https://github.com/teamBuzzle/cozzle/issues/new/choose) as a bug report, a feature request or a question. Questions can be written in any language. How-to guides live in the [wiki](https://github.com/teamBuzzle/cozzle/wiki).

Please report security vulnerabilities privately through a [security advisory](https://github.com/teamBuzzle/cozzle/security/advisories/new), not a public issue. See [SECURITY.md](SECURITY.md) and [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT. See [LICENSE](LICENSE).
