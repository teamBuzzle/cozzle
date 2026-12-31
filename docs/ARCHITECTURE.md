# Architecture

How cozzle is put together: which processes run, what the main modules do, how data moves, where state lives and where trust changes. Module names are files under `src/`. For the structure rules for contributors see [CLAUDE.md](../CLAUDE.md); for threats and countermeasures see [ASSURANCE_CASE.md](ASSURANCE_CASE.md).

## Processes

cozzle is a local desktop program written in Rust with the gpui UI toolkit. It has no server of its own. These executables are built from this repository (`Cargo.toml`):

| Process | Binary | Role |
|---|---|---|
| App | `cozzle` (`src/main.rs`, `src/app.rs`) | The one window: workspaces and tabs, terminal, browser, editor, Git, agent panels. Owns the loopback control channel. |
| Terminal host | `cozzle-cli pty-host` (`src/pty_host.rs`) | Holds the shells and their output so terminals survive an app restart or update. Started by the app, runs apart from it, ends when its last terminal closes. On Windows terminals run inside the app instead. |
| Computer use helpers (macOS) | `cozzle-computer` (`src/bin/cozzle-computer.rs`), twice in `cozzle.app/Contents/Helpers` with an identity each | Hold the macOS permissions for other apps, ask the person and act (`src/computer/`). One process per confirmation, started through Launch Services so that macOS does not count it as cozzle. |
| Computer use helper (Linux, Windows) | `cozzle --computer-helper` (`src/computer/linux_helper.rs`, `src/computer/win_helper.rs`) | The same for systems that have no permission to hold. cozzle starts itself again on a socket of its own, one process per confirmation. On Linux in X11 sessions only. |
| CLI | `cozzle-cli` (`src/bin/cozzle-cli.rs`), also linked as the `cozzle` command inside cozzle terminals | Small client. Subcommands: `pty-host`, `statusline` and `agent-hook` (called by agent CLIs), and the `cozzle ...` commands that agents and users type, which are sent to the app. |

Other programs cozzle starts, always as separate processes with explicit arguments: `git` and `gh`/`glab` (`src/workspace.rs`, `src/git_ops.rs`, `src/forge.rs`), `curl` (avatars, updates and the optional Chromium engine), `ssh` and `sftp` (remote workspaces and saved logins, `src/remote.rs`, `src/ssh_auth.rs`), `docker` or `podman` (agent containers, `src/container.rs`), language servers (`src/lsp/`), debug adapters (`src/dap/`), and the agent CLIs themselves (Claude Code, Codex and others, `src/agent_cli.rs`).

## Main modules

- **Window and UI**: `src/app.rs` (whole window), `src/*_view.rs` (split-out views), `src/menubar.rs`, `src/shortcuts.rs`, `src/theme.rs`. UI text comes from `src/i18n.rs` and `locales/*.json` (8 languages).
- **Terminal**: the Ghostty engine through `gpui-cn`; the app side is `src/pty_client.rs`, the wire format `src/pty_proto.rs`, and helpers such as `src/term_link.rs`, `src/term_find.rs`, `src/program_status.rs`.
- **Agents**: `src/sessions.rs` (finding session records), `src/agent_files.rs` (session records of the other agents), `src/session_db.rs` (reading their SQLite files with bounds), `src/agent_config.rs` (each agent's files for the Agent panel), `src/subagents.rs` (the other agents' records: `src/subagents/other.rs`), `src/agent_state.rs`, `src/ai_edits.rs`, `src/usage.rs` (usage from the status line), `src/agent_hooks.rs`, `src/agent_guide.md` (text injected into agents), `src/worktree.rs`.
- **Git**: `src/workspace.rs` (status, hardened git calls), `src/git_ops.rs` (graph actions), `src/graph*.rs`, `src/scm.rs`, `src/avatar.rs`.
- **Browser**: `src/browser*.rs` (WKWebView on macOS, WebKitGTK on Linux, WebView2 on Windows through `wry`; on Apple silicon the user can choose Chromium instead, `src/browser_cef.rs`), the download and loading of that engine in `src/cef_store.rs` and `src/cef_runtime.rs`, saved logins in `src/logins*.rs` and `src/login_vault.rs`, WebMCP in `src/webmcp.rs`.
- **Files and editor**: `src/file_ops.rs`, `src/code_editor.rs`, `src/search.rs`, `src/lsp/`, `src/dap/`.
- **Control channel**: `src/ipc.rs` (server, tokens) and `src/commands.rs` (what each `cozzle` command does).
- **Computer use**: `src/computer/` (the helper: `rules.rs` what is never allowed, `engine.rs` the check of every command, `serve.rs` the socket, `mac_*.rs`, `linux_*.rs` and `win_*.rs` the system calls), `src/computer_link.rs` (the setting and the line to the helper) and `src/cli_computer.rs` (commands and settings card).
- **Settings and policy**: `src/settings.rs` (user file plus project `.cozzle/settings.json`, allowlisted), `src/policy.rs` (organization policy), `src/audit.rs` (optional local audit log).
- **Updates**: `src/update.rs`, `src/update/install.rs`, `scripts/install.sh`.
- **Isolation features**: `src/container.rs` (agents in a container), `src/remote.rs` and `src/remote_fs.rs` (SSH workspaces).
- **Saved SSH logins**: `src/ssh_logins.rs` (list and secrets), `src/ssh_auth.rs` (the one gate for every terminal and SFTP tab, and the broker that answers `ssh`; on Windows, where `ssh` cannot share a connection, also for the file and Git access of a folder whose terminal signed in), `src/ssh_known.rs` (host keys), `src/ssh_kind.rs` (whether a server allows a shell, SFTP or both), `src/ssh_peer.rs` (which process asks), `src/ssh_askpass.rs` (the helper in `cozzle-cli` that `ssh` runs), `src/ssh_logins_view.rs` and `src/ssh_view.rs` (settings and cards).
- **Files tab (SFTP)**: `src/sftp.rs` (the protocol, spoken over the pipes of `ssh -s <host> sftp`), `src/sftp_transfer.rs` (copies files and folders; names, clashes, temporary files), `src/safe_dir.rs` (local files below an open folder, without following links), `src/sftp_session.rs` (the thread of one connection), `src/sftp_view.rs` (the tab) and `src/sftp_tab.rs` (opening it, `cozzle ssh ls|get|put`).

## Data flow

1. **User input**: window events go to `app.rs`, which updates the active tab (terminal, browser, editor, Git or agent view).
2. **Terminal**: the app sends keystrokes to the terminal host over a Unix socket (`pty_proto` frames), the host writes them to the shell's pty and sends output back; the app renders it with the Ghostty engine. The host keeps the last 2 MiB of output per terminal in memory, so a restarted app can reattach.
3. **Agents control the app**: a program in a cozzle terminal runs `cozzle <command>`. The CLI reads the app's address and token from environment variables (or the app file for terminals that outlived a restart) and sends one JSON request to `127.0.0.1`. `ipc.rs` checks the token and hands the request to `commands.rs`.
4. **Agents report state to the app**: the agent CLI calls `cozzle-cli statusline` or `cozzle-cli agent-hook`, which write small state files for the app to read. The app also reads agent session records on disk (`sessions.rs`, `agent_files.rs`). Parsers ignore unknown fields.
5. **Network**: the app itself makes only avatar requests, the update check and, when the user chose Chromium tabs, the engine download through `curl`. Everything else comes from what the user or an agent asked for (browser pages, `git push`, the agents' own traffic). Every request is listed in [Security and privacy](wiki/Security-and-Privacy.md#outbound-network-requests).
6. **Updates**: the app downloads the release archive, `SHA256SUMS.txt` and its signature, verifies the signature with the built-in public key, then the archive hash, then swaps the program (`update/install.rs`).

## Where state lives

All state is on the user's computer; none is sent anywhere. The full table is in [Security and privacy](wiki/Security-and-Privacy.md#what-stays-on-disk). In short:

- `~/.config/cozzle/`: `settings.json`, `session.json` (workspaces, tabs, addresses), `logins.json` and `ssh-logins.json` (no passwords), `logins.vault` (Linux and Windows only, encrypted), extensions and user scripts.
- Passwords and two-factor secrets on macOS: the Keychain, services `Cozzle Browser Login` and `Cozzle SSH Login`.
- `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/`: agent state files, mode 600, deleted after 7 days.
- Terminal host socket and token, and each app's file (`app-<pid>.json`, address and token): a mode 700 folder (`$XDG_RUNTIME_DIR/cozzle` or `~/Library/Caches/cozzle/pty`), files mode 600.
- `~/.cache/cozzle/`: avatars and the per-user `cozzle` command link.
- Browser cookies and site data: the operating system's web view store. Session cookies, which it drops at quit, also in `~/.config/cozzle/` (`src/browser_data.rs`): as they are with mode 600 on macOS, sealed on Windows and Linux (`src/session_cookies.rs`, `src/cookie_key.rs`). Chromium tabs keep their own in `~/Library/Application Support/cozzle/`, next to the downloaded engine; nothing is copied between the two.
- A project's own `.cozzle/settings.json`, `.cozzle/launch.json`, `.devcontainer/devcontainer.json` and `.claude/` are repository content, read under the limits below.

## Trust boundaries

| Boundary | Trusted side | Untrusted side | What enforces it |
|---|---|---|---|
| Repository contents | cozzle code, the user's settings | Files in any opened repository (`.git/config`, `.cozzle/settings.json`, `.devcontainer`, `.claude/settings*.json`, file text) | Allowlisted project settings, hardened git, no project hook or statusLine commands ([ASSURANCE_CASE.md](ASSURANCE_CASE.md)) |
| Control channel | App | Programs in cozzle terminals, other local users | Loopback only, 48-character random token, 4 MB request cap, same-user folders and modes |
| Terminal host | App | Other local users | Mode 700 folder, mode 600 socket and token, token as first message |
| Web pages | App UI | Page scripts, extensions the user installed | Separate script world on macOS, per-tab secret elsewhere, navigation limits |
| Agent content | The user and the injected guide | Web pages, files, issue text, other agents' output | Guide rule (advisory) plus the hard limits on what a request can do |
| Agent session files | App | Session files and databases of any agent, and those in an opened project | Size and entry limits, no links out of the folder, `sqlite3 -safe -readonly` with a time and output limit, a project's database only in a trusted folder |
| Network | The signed release | Everything on the wire | HTTPS, Ed25519-signed checksums, version rollback refused |
| Container and SSH tabs | Host app | The agent in the container or the remote host | Only the workspace mounted, capabilities dropped, scoped token that may send only `hook` and `notify` |
| SSH sign-in | The app and the `ssh` it started | The server, jump hosts, text they send, other programs that call the helper | Pinned host key, exact prompt, peer process check, random token per connection, secret released once per connection |
| Other apps on the computer | The helper for computer use | Agents, programs in cozzle terminals, cozzle itself, text in the apps | Only the helper has the permission; it asks the person, checks who calls and what is called for each command ([ASSURANCE_CASE.md](ASSURANCE_CASE.md)) |
| Organization policy | Policy source (managed preferences, registry, root-owned file) | The user | Policy only makes the app stricter |
