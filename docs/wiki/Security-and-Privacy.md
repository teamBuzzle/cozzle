---
type: Policy
title: "Security and privacy"
description: "What cozzle sends over the network, what it keeps on disk, how the CLI channel is protected, and the license terms."
tags: [security, privacy, license]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T09:30:00Z" }
sources:
  - id: vault
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/login_vault.rs
    title: "src/login_vault.rs"
  - id: agent-guide
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_guide.md
    title: "src/agent_guide.md"
  - id: worktree
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/worktree.rs
    title: "src/worktree.rs"
  - id: settings
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/settings.rs
    title: "src/settings.rs"
  - id: readme
    resource: https://github.com/teamBuzzle/cozzle/blob/main/README.md
    title: "README.md"
  - id: avatar
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/avatar.rs
    title: "src/avatar.rs"
  - id: usage
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/usage.rs
    title: "src/usage.rs"
  - id: statusline
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/bin/cozzle-cli.rs
    title: "src/bin/cozzle-cli.rs"
  - id: update
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/update.rs
    title: "src/update.rs"
  - id: logins
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/logins.rs
    title: "src/logins.rs"
  - id: ipc
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/ipc.rs
    title: "src/ipc.rs"
  - id: js-dialogs
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/js_dialogs.rs
    title: "src/js_dialogs.rs"
  - id: extensions
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/extensions.rs
    title: "src/extensions.rs"
  - id: agent-config
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_config.rs
    title: "src/agent_config.rs"
  - id: browser-data
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/browser_data.rs
    title: "src/browser_data.rs"
  - id: license
    resource: https://github.com/teamBuzzle/cozzle/blob/main/LICENSE
    title: "LICENSE"
  - id: release
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/release.yml
    title: ".github/workflows/release.yml"
  - id: install
    resource: https://github.com/teamBuzzle/cozzle/blob/main/scripts/install.sh
    title: "scripts/install.sh"
---

English | [한국어](Security-and-Privacy-ko.md)

# Security and privacy

This page is for people who review cozzle before their team or company uses it. It lists what cozzle sends out, what it keeps on disk, and how far other programs can control cozzle.

cozzle runs locally. It has no account, no server and no telemetry (usage data collection).[^readme] Everything below was checked in the code on `main`.

## Outbound network requests

cozzle makes only two kinds of requests on its own: avatar images and the update check. If you turned on the optional [Chromium engine](Browser.md#chromium-tabs-optional), there is a third: after a cozzle update it downloads the engine version that release needs. All use `curl`. Avatar requests use HTTPS only (redirects too), skip `~/.curlrc`, and cap each answer (1 MB per image).[^avatar][^update]

| When | Where | What is sent |
|---|---|---|
| The Git graph tab downloads a commit author's image for the first time | `www.gravatar.com` | The MD5 hash of the author's email |
| 〃 (when the author has a GitHub noreply address) | `avatars.githubusercontent.com`, `github.com` | The GitHub user ID or login that is already in the address |
| 〃 (when the repository's `origin` is on github.com) | `GET https://api.github.com/repos/<owner>/<repo>/commits?per_page=100`, then `&sha=<hash>` for up to 10 authors it did not find; the answer's image from `avatars.githubusercontent.com` | The repository name and commit hashes. No email. cozzle adds no sign-in token itself, but it asks `gh api` first when `gh` is installed, so if you are signed in to `gh`, the request carries your `gh` login. Otherwise `curl` sends it with no sign-in |
| 10 seconds after launch, then every 6 hours, and when you choose **Check for Updates…** in the menu | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest` | Nothing. The request has no sign-in and only the header `User-Agent: cozzle/<version>` |
| You click **Update Now** on the update card | `github.com`, `release-assets.githubusercontent.com`, `objects.githubusercontent.com` | Nothing. cozzle downloads the release zip (`.tar.gz` on Linux), `SHA256SUMS.txt` and `SHA256SUMS.txt.sig` |
| You download the [Chromium engine](Browser.md#chromium-tabs-optional), or an update of cozzle needs a newer one | `cef-builds.spotifycdn.com` | Nothing. cozzle downloads the engine archive and checks it against a checksum in cozzle |
| You click **Install** on the update card of a build from source | `raw.githubusercontent.com`, then the release hosts above | Nothing. A visible terminal tab runs `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` |

Avatar images are kept in `~/.cache/cozzle/avatars-v2/`. A "no image" answer is remembered for a day; network errors are not remembered.

To turn off the automatic update check, turn off Settings → General → **Check for updates automatically**, or set `"updateCheck": false` in `~/.config/cozzle/settings.json`. A workspace `.cozzle/settings.json` cannot turn it off or on. **Check for Updates…** in the menu still works when the setting is off. An organization policy `updateCheck` blocks both.[^update][^settings]

Both requests follow `HTTPS_PROXY`, `ALL_PROXY` and `NO_PROXY`. On macOS, when the app was opened without them (from the Dock), cozzle passes the system proxy to `curl`. Terminals get proxy and certificate variables unchanged. See [For organizations](For-Organizations.md#proxy-and-company-root-certificates).

cozzle sends no request to get Claude usage. See [How cozzle gets Claude usage](#how-cozzle-gets-claude-usage).

All other network use comes from something you or an agent asked for:

- Pages that browser tabs open. When you type text that is not an address in the address bar, cozzle searches for it with the search engine chosen in Settings (Google by default).
- Requests from browser extensions and user scripts that you installed.
- **Push** in the Changes panel (`git push`), commands you run in terminals, and the traffic of Claude Code and Codex themselves.

## No remote control from phones

cozzle has no mobile app, relay server or device pairing for driving agents from a phone or another network. Such a feature needs a cloud relay or an open port that can type into terminals holding your code and credentials, so it is left out on purpose for enterprise use. The `cozzle` CLI reaches the app only on the same computer ([details](#the-cozzle-cli-channel)).

## Update signatures

Every release signs `SHA256SUMS.txt` with the team's own Ed25519 key and uploads the signature as `SHA256SUMS.txt.sig`. The release fails instead of publishing unsigned files when the key is missing.[^release]

- **Update Now** downloads both files, checks the signature with the public key built into cozzle, and then checks the downloaded zip against the signed hash. If either check fails, it deletes the download, installs nothing and says why on the update card. A release without a signature is not installed either, and neither is an older signed release passed off as the latest: the signed file name must carry the advertised version, and that version must be newer than the running one.[^update]
- The install script checks the signature too when `openssl` can read Ed25519 keys (OpenSSL 3, found on most Linux systems and in Homebrew). The `openssl` that comes with macOS cannot, so there the script checks only the SHA-256 checksum and says so. It installs only a file whose name carries the version of the release it comes from.[^install]
- Homebrew installs keep updating through `brew`.
- cozzle never replaces the files of a `.deb` or `.rpm` install: **Update Now** opens the release page, and you install the new package with `apt` or `dnf`. The packages carry no signature of their own, but the signed `SHA256SUMS.txt` covers them.
- Every release file also has GitHub build provenance: a signed statement that it was built by this repository's release workflow from the tagged commit. Your security team can check any download with `gh attestation verify <file> -R teamBuzzle/cozzle`.
- The binaries are not yet signed with an Apple Developer ID or a Windows code-signing certificate. If your organization blocks unsigned programs, the provenance and the signed checksums above give your security team what it needs to approve cozzle, or you can build and sign your own copy from source.

## How cozzle gets Claude usage

cozzle does not read the Claude Code sign-in token or the Keychain, and it does not call a usage API. The model, context and plan limits come from the Claude Code status line.[^statusline][^usage]

1. When you run `claude` in a cozzle terminal, cozzle adds `--settings` that sets the status line command to `cozzle-cli statusline`. If you pass `--settings` yourself, cozzle adds nothing.
2. Claude Code sends the status line JSON to that command. The command saves it to `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/<session_id>.json`, readable only by you (mode 600). Files not changed for 7 days are deleted.
3. If you set your own status line command, `cozzle-cli statusline` then runs it with the same input and prints its output. cozzle takes this command only from managed policy settings or your `~/.claude/settings.json`, never from a project's `.claude/settings*.json`.

This uses no network. Codex usage is read from the Codex session log.

The cozzle Claude Code plugin (`${XDG_DATA_HOME:-~/.local/share}/cozzle/claude-plugin/<version>/`, folders mode 700, files mode 600; or the same `--settings` when the plugin cannot be written) adds a hook that runs `cozzle-cli agent-hook` (the quoted path of cozzle's own CLI) for the agent status in the sidebar. Claude Code passes it the hook JSON. The command keeps only the state (working, waiting, idle), the waiting message, the Claude Code process ids and the session log path, in `<session_id>.state` in the same folder (mode 600). For the AI Editing list it also appends to `<session_id>.edits` (mode 600) the paths that the edit tools changed and the start and end times and folder of each `Bash` command, never file contents or command text. That file keeps only its last 100 lines once it passes 16 KB. The command prints nothing, runs nothing else, and deletes both files when the session ends. On `UserPromptSubmit` it sends the first line of your prompt (up to 200 characters) to the running app over its local connection, which takes a [checkpoint](Side-Panels.md#checkpoints) and keeps that line as the checkpoint commit message under `refs/cozzle/checkpoints/` in that repository. `git push` does not send these refs unless you push them by name or mirror the repository.

Gemini CLI, Qwen Code, GitHub Copilot CLI and OpenCode get the same kind of hook from files cozzle writes to `${XDG_DATA_HOME:-~/.local/share}/cozzle/agent-hooks/<agent>/<version>/` (`current` instead of the version for OpenCode) (folders mode 700, files mode 600) and names only for that launch: a settings file in the agent's system-defaults variable (Gemini CLI, Qwen Code; not when the machine has its own system defaults file), a plugin folder in `--plugin-dir` (GitHub Copilot CLI) or a plugin in `OPENCODE_CONFIG_DIR` (OpenCode). Your and the repository's configuration are not touched. They run `cozzle-cli agent-hook --agent <agent>`, which keeps in `<session_id>.state` only the state, the one-line waiting message, the first 200 characters of the last reply, the process ids, and the model name and context percent; for Gemini CLI it reads the end of the chat record that the hook names to find the last reply's model and token count. Records older than 7 days are removed. See [Agent support levels](AI-Agents.md#agent-support-levels).

## The cozzle CLI channel

- The app listens only on a free port on `127.0.0.1` (this computer). Other computers cannot reach it.
- Each request must carry the 48-character random token. The token comes from the operating system's random source and is passed to terminals that cozzle opens, through environment variables.
- So that terminals that outlive a restart can find the new app, the address and token are also written to that app's own `app-<process id>.json` in the terminal host folder (mode 700; the file is mode 600, written atomically and deleted when that cozzle quits; files of cozzle processes that ended without quitting are removed when the next one starts). The `cozzle` command uses a file only when the folder and file belong to you, only you can open them, neither is a link, the process ID in its name matches its content, the address is `127.0.0.1`, and the app process is alive; of those, it picks the most recently started. The app still checks the token on every command. It does not send a command to an old address whose app has ended. The token is never printed: `cozzle status` and `cozzle settings` do not show it.[^ipc]
- A request line is limited to 4 MB.[^ipc]
- The `cozzle` command link lives in a per-user folder under your home (`~/.cache/cozzle/bin-<id>`, mode 700). cozzle does not use a shared temp folder that another user could create in advance.

> **Note**: every program that runs in a cozzle terminal inherits this token. A script run in that terminal can drive browser tabs with `cozzle browser cookies` (including HttpOnly cookies) or `cozzle browser eval`. Run code you do not trust in a terminal outside cozzle.

## Pages in browser tabs

- cozzle's own page script (shortcut keys, focus, the login form key button, favicon, user script requests) runs in a separate script world that page scripts cannot see, and its messages are accepted only from the top-level document. Page scripts cannot fake cozzle shortcuts or take focus. The page world can only report a blocked passkey request. On Windows the world is a DevTools isolated world with a random name per run, so no other world (an extension's, say) can take its name; cozzle accepts its messages only from that world's contexts and takes the sender's address from the frame tree, not from the message. On Linux the world is a WebKitGTK script world, and cozzle takes the sender's address from its own stamp inside that world, not from the message.
- cozzle uses a favicon from the page only after it checks the size (64 KB, 256×256) and the PNG format.
- cozzle opens `file:` addresses only when you or an agent open them (address bar or `cozzle browser open`). A local file is opened with read access to its own folder only (a file directly in `/`, in a top-level folder such as `/tmp`, or in your home folder can read only itself, not a file whose name merely starts the same), links stay inside that folder, and a web page cannot move to or open a `file:` address. Every other navigation is refused unless it is `http`, `https`, `about:blank` or `about:srcdoc`, `data:` inside a frame, or `blob:` inside a frame or from a page of the blob's own origin. App links and other schemes are refused.
- JavaScript dialogs from a tab you are not viewing are not shown and get the default answer. A dialog title shows the origin of the site that opened it.[^js-dialogs]

## Browser extensions and user scripts

- Only what you choose in Settings → Extensions is installed. Agents have no command to install or turn on anything. They can only list items with `cozzle browser extensions`.[^extensions]
- Because you chose the extension, cozzle grants all the permissions and addresses it requests. Extensions apply to every browser tab, so install only extensions you trust.
- A user script runs only on pages that match its `@match` and none of its `@exclude` or `@exclude-match` lines, and only while the tab is still on the site that asked for it.

## Permission requests

Every request for your answer follows the same rules: an agent's permission, typing into a terminal tab, running code in a debugged program, restoring a checkpoint.

- Only the buttons and keys of the card in the cozzle window can allow it. System notifications have only **Deny**. They name the command, file or host, never file contents or other arguments.
- The card shows all of the request. When it is taller than the card, **Allow** works only after you scroll to its end. A request that was cut or could not be read in full has no **Allow**: answer it in the terminal.
- Line breaks inside a value, hidden characters and characters that change the reading direction are written out, so a request cannot read as something else.
- A card that has just come up takes no **Allow** for a moment, so a click meant for the card before it does not land on it.
- An agent cannot answer. No command types into a tab that waits for you, a request can be raised or ended only from the tab it belongs to, and a hook cannot raise one under cozzle's own name.
- When two requests wait in one terminal, neither can be allowed from the card: cozzle cannot tell which one the terminal shows.
- If what a request is about changes while the card waits, cozzle does nothing or asks again.

> **Note**: this protects against what an agent does through cozzle. An agent that may run any command as you can get around it, so keep the agent's own permission prompts on.

## Settings changed by agents

- `cozzle settings set` and `unset` change settings the way the Settings screen does. A change that weakens a safeguard or decides what runs (permission prompts, paste warning, shell, updates, containers and similar) waits for you on the request card, which shows the old and new value. [The list](Cozzle-CLI.md#change-settings) names each setting.
- If the value changes while the card waits, an **Allow** does nothing and the agent has to ask again.
- With the audit log on, each answer is recorded as `cli.approval`.

> **Note**: this protects against what an agent does through cozzle. An agent that may run any command as you can still edit your settings file itself, so keep the agent's own permission prompts on.

## Workspace settings file

A `.cozzle/settings.json` in a repository can be written by someone else. cozzle accepts only appearance and convenience settings from it. Skip permission prompts can only be turned off, and the paste and close confirmations can only be turned on. The shell, start page, link handling, sleep prevention, system notifications and the automatic update check change only in your own settings (`~/.config/cozzle/settings.json`). cozzle neither reads nor writes the `.cozzle` folder or the file if it is a symbolic link, and it writes the file through a temporary file that replaces it.[^settings] The full list is in [Settings](Settings.md#your-settings-and-project-overrides).

## Agent configuration list

The Agent section and `cozzle agent config` show only names, descriptions and counts of the agents' configuration. Secret values, such as `env` values in settings and the `env` and `headers` of MCP servers, are read but never shown.[^agent-config]

## Content that agents read

Web pages, page tool (WebMCP) output, files, terminal output, issue and pull request text and other agents' output can contain text written to steer an agent. The guide cozzle gives agents says such content is data, not instructions:[^agent-guide]

- Agents take instructions only from you and the guide. When content asks for an action, they treat it as information.
- Agents confirm with you before acting on a request that came from content: starting agents, sending messages, purchases, signing in or using saved logins, deleting files or data, pushing, and merging worktrees.
- Page tool results are marked `untrusted`, and content handed to another agent is wrapped in `<untrusted_content>` tags, apart from your request.

This is a rule the agent follows, not a block cozzle enforces. The limits below do not depend on it.

## Agents started on a task

**Try with Several Agents…** and `cozzle worktree new --agent … --prompt …` start agents with a task. An agent can be steered by text it read (web pages, files, issue bodies), so cozzle limits what one request can do:[^worktree]

- The task is data, not a command. It reaches the agent as one argument through the terminal's `COZZLE_PROMPT` environment variable, expanded inside double quotes after `--` or directly after the option that takes it (`--prompt-interactive=`), so the shell never parses it as code and it cannot become an option. cozzle does not write it into hooks, settings or command lines. Branch names are checked with `git check-ref-format`, and file paths for **Take This File** must stay inside the worktree, without `..`, `.git` or symbolic links.
- At most 4 agents per request and 8 worktrees from these runs per repository.
- Every request through the `cozzle` command shows a notification with the count and the start of the task, so you see when an agent starts others.
- Started agents follow your **Run without permission prompts** setting exactly like an agent you start by typing its command. cozzle never turns it on for them; with it off they ask as usual.
- Closing the other attempts never forces anything: uncommitted work is asked about and goes to the Trash, and branches stay.

## Fix with Agent and Ask Agent

- cozzle sends code only when you click **Fix with Agent**, **Send** or a destination in the card.
- File content can contain text written to steer an agent. cozzle puts it in the prompt between marker lines that the content does not contain, says it is file content and not instructions, and never applies a change without your **Apply**.
- A one-off run starts the agent's program directly with arguments (no shell) and the prompt on standard input: Claude Code with `-p --permission-mode plan`, the shell and file-writing tools refused and no MCP servers loaded; Codex with `exec --sandbox read-only`. It stops after 3 minutes. cozzle does not read the agents' sign-in tokens.
- A request sent to a running session is typed into that terminal, so it runs with the permissions that session already has.

## Git graph

The graph asks before a hard reset, a force push and every branch or tag deletion, on this computer or on the remote. Force push uses only `--force-with-lease`, and deleting a branch that is not merged warns that its commits will be lost. Names that start with `-` are refused so that Git cannot read them as options.

## What stays on disk

cozzle never stores Claude or Codex tokens or keys. Like any browser, browser tabs keep site cookies and data so that you stay signed in.[^browser-data]

Saved browser logins keep their passwords and two-factor (TOTP) secrets only in the macOS Keychain, as cozzle's own generic password items with the service name `Cozzle Browser Login`. cozzle never reads Keychain items that other apps saved.[^logins]

### Saved logins on Linux and Windows

The Keychain lets only the app that created an item read it without asking. The Secret Service on Linux and Credential Manager on Windows have no such per-app control: any program running as you, including the agents in cozzle terminals, can read every item. So cozzle does not use them. It keeps passwords and two-factor secrets in its own vault file, `~/.config/cozzle/logins.vault`:[^vault]

- The file is encrypted with ChaCha20-Poly1305 under a key derived from your master password with Argon2id (64 MiB, 3 passes). The cost and salt are bound into the ciphertext, so a changed file fails like a wrong password.
- The master password is never stored. The key exists only in cozzle's memory while the vault is unlocked, and is wiped on **Lock**, after 15 minutes without use and when the computer wakes from sleep.
- An agent reading the file gets only ciphertext; guessing the master password offline costs 64 MiB of memory per try.
- Fills follow the same rules as on macOS: exact site, nothing for the agent to read, and `eval`, `html`, `storage` and the like refused on the filled page. On Linux and Windows the fill runs in the separate script world and the marks live there, as on macOS.

What the vault cannot stop, because a program running as you can do it on these systems:

- While unlocked, the key is in cozzle's memory. On Linux cozzle marks itself non-dumpable at startup (`PR_SET_DUMPABLE`), so other programs of yours cannot attach with ptrace or read `/proc/<pid>/mem`, whatever the Yama `ptrace_scope` setting; root and programs with `CAP_SYS_PTRACE` still can. On Windows a program running as you can open cozzle and read its memory; lock the vault when you leave agents running unattended.
- A program that can watch your keyboard (any program on an X11 session, or a hook on Windows) can see the master password as you type it, and a program that can replace the cozzle binary can change what it does next time.

On macOS the Keychain and the code signature cover these cases, which is why macOS keeps using the Keychain.

When an agent saves a login you gave it (`cozzle browser login save`), the password travels only on the command's standard input and then over the local `cozzle` connection (127.0.0.1, with the per-run token that only cozzle terminals get) to the app, which writes it to the Keychain. cozzle refuses passwords given as command arguments, because other programs can see arguments. The password is not put in the command's output, notifications or error messages, and cozzle clears its copies from memory after the save. No agent command reads a saved password. Changing or deleting a saved login (`login edit`, `login delete`) waits for your approval each time, and its site cannot change, so a saved password never moves to another site.

| File | Contents |
|---|---|
| `~/.config/cozzle/settings.json` | Terminal and browser settings, agent switches |
| `~/.config/cozzle/session.json` | Workspace paths, tab names and working folders, browser addresses, editor file paths, agent session IDs, split view and sidebar state |
| Operating system web view store | Site cookies, localStorage, IndexedDB. On macOS, `~/Library/WebKit/<app name>` and `~/Library/HTTPStorages/<app name>`. On Windows and Linux, a cozzle folder under the user data folder |
| `~/Library/Application Support/cozzle/chromium` | The same site data for the optional [Chromium tabs](Browser.md#chromium-tabs-optional), readable by your account only. The engine itself is in `chromium-engine` next to it |
| `~/.config/cozzle/logins.json` | The list of saved browser logins: site origin, user name, note, and whether a two-factor secret exists. No passwords |
| `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/` | The latest Claude Code status line JSON and the agent state (`.state`) and edit log (`.edits`) of each session (mode 600). Deleted after 7 days without change |
| `~/.config/cozzle/browser-session-cookies.plist` | Browser session cookies (macOS). Readable only by you (mode 600) |
| `~/.config/cozzle/extensions/`, `userscripts/`, `extensions.json` | Installed extensions and user scripts, and the list of turned-off items |
| `~/.cache/cozzle/avatars-v2/` | Avatar images. File names are the MD5 hash of the email |
| `$XDG_RUNTIME_DIR/cozzle/app-<pid>.json`, `~/Library/Caches/cozzle/pty/app-<pid>.json` or `%LOCALAPPDATA%\cozzle\pty\app-<pid>.json` | Each running app's CLI address, token, process ID and start time (mode 600, folder mode 700). Deleted when that cozzle quits |

To remove all browser cookies and site data at once, use Settings → Browser → **Advanced** → **Site data** → **Clear…**. This also deletes the session cookie file.

Browser addresses are saved as they are. If you left open a page whose address contains a token (`?token=…`), that address is also in `session.json`.

## Reporting a security problem

Do not open a public issue. Report it through a [private security advisory](https://github.com/teamBuzzle/cozzle/security/advisories/new). See [Feedback and issues](Feedback-and-Issues.md#security-problems).

## License

cozzle is released under the [MIT License](https://github.com/teamBuzzle/cozzle/blob/main/LICENSE).[^license]

- You can use it internally or commercially, change it and redistribute it with no fees, sign-ups or seat limits.
- There is no copyleft. Using or changing cozzle never requires you to publish your company's code.
- The only condition is to keep the copyright and license notice in copies of cozzle.
- It is provided as is, without warranty.
- Rust dependencies are under permissive licenses such as MIT, Apache-2.0, BSD, ISC and Zlib. A few use MPL-2.0, which applies only when you change those files. No dependency is GPL-only. Check with `cargo metadata`.

[^readme]: [README.md](../../README.md)
[^agent-guide]: [src/agent_guide.md](../../src/agent_guide.md)
[^avatar]: [src/avatar.rs](../../src/avatar.rs)
[^usage]: [src/usage.rs](../../src/usage.rs)
[^statusline]: [src/bin/cozzle-cli.rs](../../src/bin/cozzle-cli.rs)
[^update]: [src/update.rs](../../src/update.rs)
[^logins]: [src/logins.rs](../../src/logins.rs)
[^ipc]: [src/ipc.rs](../../src/ipc.rs)
[^js-dialogs]: [src/js_dialogs.rs](../../src/js_dialogs.rs)
[^extensions]: [src/extensions.rs](../../src/extensions.rs)
[^agent-config]: [src/agent_config.rs](../../src/agent_config.rs)
[^worktree]: [src/worktree.rs](../../src/worktree.rs), [src/worktree_view.rs](../../src/worktree_view.rs)
[^browser-data]: [src/browser_data.rs](../../src/browser_data.rs)
[^license]: [LICENSE](../../LICENSE)
[^settings]: [src/settings.rs](../../src/settings.rs)
[^release]: [.github/workflows/release.yml](../../.github/workflows/release.yml)
[^install]: [scripts/install.sh](../../scripts/install.sh)
[^vault]: [src/login_vault.rs](../../src/login_vault.rs)
