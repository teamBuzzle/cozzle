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
  - id: session-cookies
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/session_cookies.rs
    title: "src/session_cookies.rs"
  - id: keychains
    resource: https://developer.apple.com/documentation/technotes/tn3137-on-mac-keychains
    title: "TN3137: On Mac keychain APIs and implementations"
  - id: keychain-client
    resource: https://github.com/apple-oss-distributions/Security/blob/db15acbe6a7f257a859ad9a3bb86097bfe0679d9/securityd/src/clientid.cpp
    title: "securityd/src/clientid.cpp (Apple)"
  - id: secure-enclave
    resource: https://developer.apple.com/documentation/cryptokit/storing-cryptokit-keys-in-the-keychain
    title: "Storing CryptoKit Keys in the Keychain (Apple)"
  - id: chromium-store
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/cef_runtime.rs
    title: "src/cef_runtime.rs"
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
- cozzle never replaces the files of a `.deb` or `.rpm` install: **Update Now** offers to run `apt` or `dnf` in a terminal tab when [cozzle's repository](Getting-Started.md#install-with-apt-or-dnf-linux) is set up, and opens the release page otherwise. The repository's index and its `.rpm` files are signed with a key used for nothing else, and apt or dnf checks it. The packages on the release page carry no signature of their own, but the signed `SHA256SUMS.txt` covers them.
- Every release file also has GitHub build provenance: a signed statement that it was built by this repository's release workflow from the tagged commit. Your security team can check any download with `gh attestation verify <file> -R teamBuzzle/cozzle`.
- The binaries are not yet signed with an Apple Developer ID or a Windows code-signing certificate. If your organization blocks unsigned programs, the provenance and the signed checksums above give your security team what it needs to approve cozzle, or you can build and sign your own copy from source.

## How cozzle gets Claude usage

cozzle does not read the Claude Code sign-in token or the Keychain, and it does not call a usage API. The model, context and plan limits come from the Claude Code status line.[^statusline][^usage]

1. When you run `claude` in a cozzle terminal, cozzle adds `--settings` that sets the status line command to `cozzle-cli statusline`. If you pass `--settings` yourself, cozzle adds nothing.
2. Claude Code sends the status line JSON to that command. The command saves it to `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/<session_id>.json`, readable only by you (mode 600). Files not changed for 7 days are deleted.
3. If you set your own status line command, `cozzle-cli statusline` then runs it with the same input and prints its output. cozzle takes this command only from managed policy settings or your `~/.claude/settings.json`, never from a project's `.claude/settings*.json`.

This uses no network. Codex usage is read from the Codex session log.

The cozzle Claude Code plugin (`${XDG_DATA_HOME:-~/.local/share}/cozzle/claude-plugin/<version>/`, folders mode 700, files mode 600; or the same `--settings` when the plugin cannot be written) adds a hook that runs `cozzle-cli agent-hook` (the quoted path of cozzle's own CLI) for the agent status in the sidebar. Claude Code passes it the hook JSON. The command keeps only the state (working, waiting, idle), the waiting message, the Claude Code process ids and the session log path, in `<session_id>.state` in the same folder (mode 600). For the AI Editing list it also appends to `<session_id>.edits` (mode 600) the paths that the edit tools changed and the start and end times and folder of each `Bash` command, never file contents or command text. That file keeps only its last 100 lines once it passes 16 KB. The command prints nothing, runs nothing else, and deletes both files when the session ends. On `UserPromptSubmit` it sends the first line of your prompt (up to 200 characters) to the running app over its local connection, which takes a [checkpoint](Side-Panels.md#checkpoints) and keeps that line as the checkpoint commit message under `refs/cozzle/checkpoints/` in that repository. `git push` does not send these refs unless you push them by name or mirror the repository.

The same plugin has a small module, `hooks/open-subagent.js`, that Claude Code 2.1.333 and later run in their own process. It does one thing: when you [click a subagent](AI-Agents.md#type-to-a-subagent), it shows that subagent. For that, cozzle puts an empty file named after the subagent's ID into `~/.local/share/cozzle/open-subagent/` and removes it again. If cozzle ends just then, the file stays until the next click. The module reads the names in that folder and the list of the session's subagents, and removes the file of the one it opened, nothing else. It never sees your prompts and never answers a permission request.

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
- A [pop-up](Browser.md#pop-ups) lies inside the area of the page that opened it, so it can't cover the address bar of that page, cozzle's request cards, menus or notices. Its header shows the address the web view reports. When another page blanks a pop-up to write its own content into it, the header stops showing the earlier address. Only web addresses show there, so text that a page puts behind `about:blank#` doesn't.
- A page gets the keyboard only when you click that page itself. The page under a pop-up can't take the keys you type after a click in the pop-up, and a new pop-up never takes them from a terminal.
- A pop-up and the page that opened it can read each other when they're on the same site, also through a frame of that site inside one of them. cozzle therefore keeps one record for all linked tabs: the sites where an agent ran a script and the sites where a saved login was filled. It never allows both on one site, and subdomains count as the same site. Where a script ran, cozzle fills no login. Where a login was filled, it refuses agent scripts. Signing in on another site than the page keeps working. The record ends when you close the linked tabs until one is left and reload that one.

## Browser extensions and user scripts

- Only what you choose in Settings → Extensions is installed, and only after you agreed in a view that names the sites it can read and change, passwords included. An agent's install or enable command only opens that view. It cannot replace a view that is already open, and a click in the first second does not count. Turning off and deleting ask on a request card.[^extensions]
- Once you agree, cozzle grants all the permissions and addresses the extension requests, also on pages where it fills a saved login. An extension or user script that runs there can read the password, also one that an agent wrote and asked you to add. cozzle itself never gives an agent a saved password. Install only what you trust.
- Your consent is for the exact files (a SHA-256 fingerprint of all of them). On Windows, WebView2 adds an index of an extension's blocking rules to its folder; cozzle accepts only those index files, and only as they were when WebView2 had added the extension. An item that another program added or changed is off until you allow it in Settings, unless that program also wrote a false consent (see the next point). Removing or replacing an item ends its consent; turning it off does not. While saved logins are locked cozzle cannot end a consent, so it turns the item off and asks you to unlock first.
- Any program that runs as you can write cozzle's files, an agent's shell included, and so could also write a false consent. So cozzle fills a saved login only when every extension and user script that ran since it started has a consent you clicked in that run, or one in a list that is kept in the Keychain or the vault with a random key. Each login stores that key with its password and goes only by the list with its key. A program that replaces the login to learn the key no longer has the password. If the list is missing or another one, cozzle asks you again. Such an item can run in your pages, read what they show, what you type and your sessions there, but cozzle gives it no saved login. cozzle asks again before every fill, and gives none until a restart when the files of an item changed while it ran.
- What this cannot stop: a program that already runs as you with full access to your account. It can tamper with stored logins, with consents and with the files and data of an allowed extension.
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

## Other apps on your computer

Agents can look at and use other apps only after you turn on [computer use](Computer-Use.md), and by default only after you confirm each app. The page lists what stays closed, how it's protected and what the limits are. It works on macOS, and as an experiment on [Linux with X11](Computer-Use.md#on-linux) and [Windows](Computer-Use.md#on-windows), which don't guard your apps themselves.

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

The Keychain lets only the app that created an item read it without asking. The Secret Service on Linux and Credential Manager on Windows have no such per-app control: any program running as you, including the agents in cozzle terminals, can read every item. So cozzle does not use them for saved logins. ([Session cookies](#session-cookies) are the one exception.) It keeps passwords and two-factor secrets in its own vault file, `~/.config/cozzle/logins.vault`:[^vault]

- The file is encrypted with ChaCha20-Poly1305 under a key derived from your master password with Argon2id (64 MiB, 3 passes). The cost and salt are bound into the ciphertext, so a changed file fails like a wrong password.
- The master password is never stored. The key exists only in cozzle's memory while the vault is unlocked. cozzle wipes it:
  - when you click **Lock**
  - after 15 minutes without use
  - when the screen locks
  - when the computer wakes from sleep
  - when cozzle quits
- **Lock saved logins after** allows a longer time, which also gives other programs running as you longer to read the key from memory. The longest time you chose is sealed into the vault file, so a program that edits `settings.json` cannot lengthen it, and a vault file with a changed time no longer opens; a project file cannot set it at all. A program that swaps in an older copy of the vault file brings back the logins and host keys of that copy, and also its time if the vault was locked.
- An agent reading the file gets only ciphertext; guessing the master password offline costs 64 MiB of memory per try.
- Fills follow the same rules as on macOS: exact site, nothing for the agent to read, and `eval`, `html`, `storage` and the like refused on the filled page. On Linux and Windows the fill runs in the separate script world and the marks live there, as on macOS.

What the vault cannot stop, because a program running as you can do it on these systems:

- While unlocked, the key is in cozzle's memory. On Linux cozzle marks itself non-dumpable at startup (`PR_SET_DUMPABLE`), so other programs of yours cannot attach with ptrace or read `/proc/<pid>/mem`, whatever the Yama `ptrace_scope` setting; root and programs with `CAP_SYS_PTRACE` still can. On Windows a program running as you can open cozzle and read its memory; lock the vault when you leave agents running unattended.
- A program that can watch your keyboard (any program on an X11 session, or a hook on Windows) can see the master password as you type it, and a program that can replace the cozzle binary can change what it does next time.

On macOS the Keychain and the code signature cover these cases, which is why macOS keeps using the Keychain.

### Session cookies

A site can keep your sign-in in a session cookie, a cookie without an expiry time. The web view drops it when cozzle quits, so cozzle saves these cookies itself, one file for each [separate session](Browser.md#separate-sessions).[^session-cookies]

| System | File in `~/.config/cozzle` | Encryption |
|---|---|---|
| macOS | `browser-session-cookies.plist`, `browser-sessions/<name>.plist` | None ([why](#session-cookies-on-macos)). Mode 600, so other accounts can't read it |
| Windows | `browser-session-cookies.sealed`, `browser-sessions/<name>.sealed` | Windows data protection (DPAPI) for your account |
| Linux | `browser-session-cookies.sealed`, `browser-sessions/<name>.sealed` | ChaCha20-Poly1305. The random key is in your keyring (Secret Service) |

This is the one place where cozzle keeps sign-in data with the help of the system's own store on Windows and Linux. The master password vault can't do it, because it is locked when cozzle starts and the first page would show you signed out.

- **What the encryption stops**: someone who copies the file, for example from a backup or another account, can't read the cookies. On Linux this holds as long as your keyring has a password.
- **What it can't stop**: a program running as you, including the agents in cozzle terminals, can use the same store and read the cookies. On macOS it can read the file.
- **Without a key**: cozzle never writes these cookies as plain text on Windows and Linux. On Linux it reads the key only while the keyring is open and never unlocks it. If the keyring is locked or missing then, cozzle saves nothing.
- **When the copy goes away**: cozzle saves every 10 seconds, so a cookie that a site removes, for example when you sign out, is usually gone from the file within 10 seconds. On Windows and Linux cozzle also saves once more when you quit it. If cozzle ends by force (a crash, a power cut or a stopped process), the file can miss the last seconds. **Clear…** under **Site data** deletes every file, and `cozzle browser session delete` deletes the file of that session.
- **Two cozzle apps at once**: when both use the same session, the one that saves last decides what is in the file.
- **What stays on Linux**: the key is the keyring item `cozzle browser session cookies`. It stays when you clear site data or uninstall cozzle, and holds no cookies. Delete it in your keyring's own app if you want it gone.
- **While cozzle runs on Linux**: it keeps the key in memory until it quits. If you lock the keyring meanwhile, cozzle goes on saving.
- **Older copies**: putting an older file back, for example from a backup, brings back the sign-ins in it, as long as the site still accepts them.
- **On a shared computer**: sign out on the site or clear site data before you quit cozzle, so that no sign-in stays behind.

### Session cookies on macOS

cozzle doesn't encrypt the session cookie files on macOS. Encryption needs a key, and a plain key file would be copied along with the cookies. The better places for the key each have a drawback, because cozzle has no Apple Developer ID or because little would be gained:

| Place for the key | What would happen |
|---|---|
| Login keychain | macOS would ask for your login Keychain password after each update, before the first page opens. When Apple didn't issue an app's certificate, macOS gives a Keychain item without asking only to the exact build that saved it or that you allowed[^keychain-client] |
| Data protection keychain | cozzle can't use it. It needs an entitlement that a provisioning profile from Apple allows[^keychains] |
| File that only this Mac's Secure Enclave can open | macOS wouldn't ask, and a copy of the key would be useless on another Mac[^secure-enclave]. But cozzle would need Swift code for it, and a Mac without a Secure Enclave would still have the plain files. Little would be gained, because cookies with an expiry time stay in the web view's own store, which cozzle doesn't encrypt |

With a key in the login keychain, cozzle could tell macOS not to ask. It then couldn't open the files after an update, and those sign-ins would be gone each time.

What stays possible:

- Whoever gets a copy of a file, for example from a backup that isn't encrypted, can read the cookies in it. They can use those sign-ins as long as the site accepts them.
- A program running as you can read the files. Encryption doesn't stop that on Windows and Linux either.

What you can do:

- **Turn on FileVault** in System Settings → Privacy & Security → **FileVault**. Whoever gets your Mac while it's off, or its disk, then needs your login password to read the files.
- **Encrypt your backup disk.** FileVault doesn't cover a copy on another disk. For Time Machine, Control-click the backup disk in the Finder and click **Encrypt**. On a network disk this erases the backups you have ([Apple's steps](https://support.apple.com/guide/mac-help/mh21241/mac)).
- **Leave the files out of what you sync or share**, such as a repository with your `~/.config` folder.
- **If a copy got out**, sign out on the sites you were signed in to.

Two other places hold sign-ins that a copy gives away. FileVault and an encrypted backup cover them too:

- **The web view's own store** has the cookies with an expiry time.
- **`~/Library/Application Support/cozzle/chromium`** has all cookies of the optional [Chromium tabs](Browser.md#chromium-tabs-optional), session cookies included. Only the folder's permissions protect them[^chromium-store], so leave this folder out of what you sync or share too.

### Saved SSH logins

| System | Where the password or passphrase is | Who can read it |
|---|---|---|
| macOS | Keychain, service `Cozzle SSH Login` | cozzle. Other programs need your approval |
| Linux and Windows | The encrypted vault `~/.config/cozzle/logins.vault` | cozzle, while the vault is unlocked |

cozzle signs in with your system's `ssh` and `sftp`. The password goes to `ssh` through OpenSSH's own helper mechanism (`SSH_ASKPASS`). It is never in an argument, an environment variable, a file, a log or the terminal.[^ssh-auth]

cozzle gives the secret only when all of these are true:

- The request comes from the system's `ssh` process that the cozzle app itself started for this connection. On macOS and Linux, another program that copies the token gets nothing. On Windows, a program running as you can pass as that process, just as it can read cozzle's memory.
- `ssh` received the server's key, and it is the key you allowed for this login. The key is stored with the secret, so editing `known_hosts` does not change it.
- The question is exactly `ssh`'s own password or passphrase question for this user and host. `ssh` marks every text a server wrote with `(user@host)`, so a server cannot imitate it.
- You started this connection with a click, a menu or a key in cozzle, or you allowed it on a card. The approval is for one connection and for the login exactly as it is now. **Test** and `cozzle ssh test` make up to three connections to [find out what the server allows](Settings.md#what-test-checks), and so does **Connect** when its terminal ends at once. After a card, `ssh open` makes no such extra connection. On Windows, the approval of a remote folder's terminal also covers the background sign-ins of that folder, until 10 minutes after the terminal ends. They pause while the vault is locked. Changing the login ends the approval. A changed SSH config for that host needs a new approval too; on Windows the background sign-ins follow it from the next terminal.
- The secret was not used in this connection yet. A refused secret is not tried again until you edit or test the login, or restart cozzle.

In every other case `ssh` asks you: in the terminal, or in the tab itself for a [Files tab](Workspaces-and-Tabs.md#files-on-a-server). This includes two-factor codes, the jump host and servers that offer only keyboard-interactive sign-in. In a Files tab, read the question before you answer, because a server can word its own questions.

- **Host keys**: the first connection shows the fingerprint in a card. A changed key ends the connection. cozzle never turns checking off.
- **Your SSH config**: while a saved secret may be used, `ssh` gets only the options that cannot run commands or weaken checks. With a `ProxyCommand`, `HostKeyAlias`, `KnownHostsCommand`, `VerifyHostKeyDNS` or `CheckHostIP` in the config, or a known-hosts path with a space or quote on macOS and Linux, cozzle does not use the secret. A server key of a kind your `HostKeyAlgorithms` leaves out ends the connection. cozzle never writes `~/.ssh/config` or your keys. `ssh` itself adds a key you allowed to `known_hosts`; on Windows cozzle adds the line `ssh` wrote for it, so your own `ssh` knows the host too when the saved secret can't be used. If a known-hosts file your config lists cannot be read, cozzle gives no secret.
- **Agents**: an agent can list names, hosts and users, and open a login after you approve. Every connection asks, even when **Ask before agents use saved logins** is off, because an agent with a shell on a server can do anything that account can. The card shows the destination, any jump host, proxy command or port forwarding, and a command that would run there, also one from your SSH config (`LocalCommand`, `RemoteCommand`). A connection you start yourself, or one to a host without a saved login, shows no such card, so those commands run as with plain `ssh`. Adding, changing and deleting always ask. No command prints a secret.
- **Tabs you did not open just now**: a tab that a command opened or showed, or that came back after a restart, asks before it signs in. If you decline, that tab does not connect, also after a restart. **Retry** in the tab connects it; if an agent made the tab or a command waits to run there, the card asks again.
- **Short addresses**: if you open `devbox` or leave out the user or a port other than 22, your SSH config decides where the address leads. If that is a saved login, cozzle asks each time and shows both. Logins opened with **Connect** do not ask.
- **Copying files**: `cozzle ssh ls`, `get` and `put` ask for every command, and the card shows the server and both paths. The allowed command copies only what the card showed. It stays inside the workspace folder and replaces files only when the card says so. Only `get` with an absolute path saves outside it, and never replaces a file there; the card then says so, and the command stops if that folder changes before the copy starts. Names from a server that contain separators, `..`, control characters or reserved Windows names are refused, and links inside folders are not followed. cozzle works from the folder it opened, so a link that another program puts there during the copy leads nowhere. Git's own folders (`.git`) are left out, also inside a copied folder.
- **Containers** have no access.

What this cannot stop:

- On macOS and Linux, while a connection is open, a program running as you can use the shared connection of that host, as with any `ControlMaster`.
- If a proxy is added to your SSH config after you click **Allow**, the connection still goes through it.
- After cozzle restarts, the panels of a remote folder follow your SSH config until a terminal signs in again.
- On Windows there is no shared connection, so Files, Search, Git and the editor sign in to a remote folder for each read, with the login its terminal was opened with, until 10 minutes after that terminal ends. They take the secret from the vault each time and stop when it locks ([remote folders](Workspaces-and-Tabs.md#remote-folders-over-ssh)).
- On Windows, a program running as you can read the memory of cozzle and `ssh`.
- On Linux with `kernel.yama.ptrace_scope` 0, a program running as you can read the memory of `ssh`.
- A program that can replace the cozzle app can change what it does.

When an agent saves a login you gave it (`cozzle browser login save`), the password travels only on the command's standard input and then over the local `cozzle` connection (127.0.0.1, with the per-run token that only cozzle terminals get) to the app, which writes it to the Keychain. cozzle refuses passwords given as command arguments, because other programs can see arguments. The password is not put in the command's output, notifications or error messages, and cozzle clears its copies from memory after the save. No agent command reads a saved password. Changing or deleting a saved login (`login edit`, `login delete`) waits for your approval each time, and its site cannot change, so a saved password never moves to another site.

| File | Contents |
|---|---|
| `~/.config/cozzle/settings.json` | Terminal and browser settings, agent switches |
| `~/.config/cozzle/session.json` | Workspace paths, tab names and working folders, browser addresses, editor file paths, agent session IDs, split view and sidebar state |
| `~/.config/cozzle/restore.json` | Unsaved editor text after a quit that did not ask, with its file path, and after an update's restart also the last lines of each terminal and the commands to run again. Mode 0600. Removed once restored, and a text once it is saved or discarded. If you always start cozzle with a folder, nothing is restored, so the file stays until you start without one or delete it. A file that cozzle cannot understand is never deleted; if there is new text to keep, it is renamed to `restore.unreadable.json` |
| Operating system web view store | Site cookies, localStorage, IndexedDB. On macOS, `~/Library/WebKit/<app name>` and `~/Library/HTTPStorages/<app name>`. On Windows and Linux, a cozzle folder under the user data folder |
| `~/Library/Application Support/cozzle/chromium` | The same site data for the optional [Chromium tabs](Browser.md#chromium-tabs-optional), readable by your account only. The engine itself is in `chromium-engine` next to it |
| `~/.config/cozzle/logins.json` | The list of saved browser logins: site origin, user name, note, and whether a two-factor secret exists. No passwords |
| `~/.config/cozzle/ssh-logins.json` | The list of saved SSH logins: name, host, port, user, sign-in method, key file path and jump host. No passwords |
| `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/` | The latest Claude Code status line JSON and the agent state (`.state`) and edit log (`.edits`) of each session (mode 600). Deleted after 7 days without change |
| `~/.config/cozzle/browser-session-cookies.plist` or `.sealed`, `browser-sessions/` | [Browser session cookies](#session-cookies). Mode 600 on macOS, encrypted on Windows and Linux |
| `~/.config/cozzle/extensions/`, `userscripts/`, `extensions.json`, `extension-consents.json` | Installed extensions and user scripts, the list of turned-off items, and the fingerprints you allowed |
| `~/.cache/cozzle/avatars-v2/` | Avatar images. File names are the MD5 hash of the email |
| `$XDG_RUNTIME_DIR/cozzle/app-<pid>.json`, `~/Library/Caches/cozzle/pty/app-<pid>.json` or `%LOCALAPPDATA%\cozzle\pty\app-<pid>.json` | Each running app's CLI address, token, process ID and start time (mode 600, folder mode 700). Deleted when that cozzle quits |

To remove all browser cookies and site data at once, use Settings → Browser → **Advanced** → **Site data** → **Clear…**. This also deletes the session cookie files.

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
[^ssh-auth]: [src/ssh_auth.rs](../../src/ssh_auth.rs), [src/ssh_askpass.rs](../../src/ssh_askpass.rs), [src/ssh_logins.rs](../../src/ssh_logins.rs)
[^ipc]: [src/ipc.rs](../../src/ipc.rs)
[^js-dialogs]: [src/js_dialogs.rs](../../src/js_dialogs.rs)
[^extensions]: [src/extensions.rs](../../src/extensions.rs)
[^agent-config]: [src/agent_config.rs](../../src/agent_config.rs)
[^worktree]: [src/worktree.rs](../../src/worktree.rs), [src/worktree_view.rs](../../src/worktree_view.rs)
[^browser-data]: [src/browser_data.rs](../../src/browser_data.rs)
[^session-cookies]: [src/session_cookies.rs](../../src/session_cookies.rs), [src/cookie_key.rs](../../src/cookie_key.rs)
[^keychains]: [TN3137: On Mac keychain APIs and implementations](https://developer.apple.com/documentation/technotes/tn3137-on-mac-keychains)
[^keychain-client]: [securityd/src/clientid.cpp](https://github.com/apple-oss-distributions/Security/blob/db15acbe6a7f257a859ad9a3bb86097bfe0679d9/securityd/src/clientid.cpp) (`partitionIdForProcess`)
[^secure-enclave]: [Storing CryptoKit Keys in the Keychain](https://developer.apple.com/documentation/cryptokit/storing-cryptokit-keys-in-the-keychain)
[^chromium-store]: [src/cef_runtime.rs](../../src/cef_runtime.rs)
[^license]: [LICENSE](../../LICENSE)
[^settings]: [src/settings.rs](../../src/settings.rs)
[^release]: [.github/workflows/release.yml](../../.github/workflows/release.yml)
[^install]: [scripts/install.sh](../../scripts/install.sh)
[^vault]: [src/login_vault.rs](../../src/login_vault.rs)
