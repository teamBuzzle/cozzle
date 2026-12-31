---
type: Policy
title: "For organizations"
description: "Managed policy (macOS profile, Windows registry, Linux file), the local audit log and its schema, proxy and company root certificates."
tags: [enterprise, policy, audit, proxy, security]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-12-03T09:00:00Z" }
sources:
  - id: policy
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/policy.rs
    title: "src/policy.rs"
  - id: audit
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/audit.rs
    title: "src/audit.rs"
  - id: proxy
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/proxy.rs
    title: "src/proxy.rs"
  - id: settings
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/settings.rs
    title: "src/settings.rs"
  - id: pty-client
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/pty_client.rs
    title: "src/pty_client.rs"
  - id: info-plist
    resource: https://github.com/teamBuzzle/cozzle/blob/main/assets/macos/Info.plist
    title: "assets/macos/Info.plist"
---

English | [한국어](For-Organizations-ko.md)

# For organizations

This page is for IT and security teams that deploy cozzle to many computers. It shows how to fix settings with a managed policy, how to collect a local audit log, and how cozzle works behind a proxy with company root certificates.

Example: turn off automatic updates and saved logins for everyone on macOS with a configuration profile ([below](#macos-configuration-profile)), then check on one computer:

```sh
cozzle settings --scope policy
```

## Managed policy

A policy is set by IT. cozzle only reads it and never writes it. The user cannot override it.[^policy]

- Precedence: **policy > project settings > user settings**.
- In Settings, a row the policy fixes shows the enforced value, cannot be changed and says **Managed by your organization**. The Extensions and Saved logins panels say the same when the policy turns them off.
- `cozzle settings` (no scope) shows the effective values and ends with `managed`: the keys the policy fixed. `cozzle settings --scope policy` shows only the policy.
- cozzle reads the policy at startup and each time the window becomes active again. A changed policy needs no restart. Turning `extensions` off applies to browser tabs opened afterwards; tabs already open keep their extensions until cozzle restarts.
- Every key is optional. Unknown keys and invalid values are ignored and logged. Two keys are exceptions. An invalid `bypassRemovals` counts as `"ask"`, the strictest step. An invalid `computerUse` forbids the feature.

### Keys

| Key | Type | Effect |
|---|---|---|
| `bypassPermissions` | `false` | **Run without permission prompts** and **Allow agents without permission prompts at once** are forced off. |
| `bypassRemovals` | `"ask"`, `"basic"` or `"wider"` | The widest step a user may choose for [deletions inside the working folder](AI-Agents.md#removals-in-the-working-folder) by an agent without permission prompts. `"ask"` fixes **Always ask** and locks the row. `"basic"` forbids **Allow more commands**. `"wider"` sets no limit. With `bypassPermissions` set to `false`, no agent counts as running without prompts, so every deletion asks anyway. |
| `allowedAgents` | list of agent ids | Only these agents are integrated: cozzle adds its guide, the skip-prompts flag and launch variables only for them. Others still run as typed. Ids: `claude`, `codex`, `gemini`, `copilot`, `qwen`, `goose`, `amp`, `cursor-agent`, `kiro-cli`, `aider`, `crush`, `opencode` (the `id` column of [src/agent_cli.rs](../../src/agent_cli.rs)). |
| `extensions` | `false` | Browser extensions are not loaded and cannot be installed. |
| `userScripts` | `false` | User scripts do not run and cannot be installed. |
| `savedLogins` | `false` | Saved logins are hidden, cannot be added and are never filled (by you or an agent). This covers browser and SSH logins. The list and Keychain items stay on disk. |
| `updateCheck` | `false` | No automatic or manual update check; **Check for Updates…** says it is turned off by your organization. |
| `updateHour` | `0` to `23` | The automatic update check runs once a day in this hour of the computer's local time, while cozzle is open, instead of at launch and every 6 hours. The Settings row is locked. **Check for Updates…** still works at any time. |
| `fanOut` | number | Most agents one **Try with Several Agents…** run may start (at most 4). `0` turns it off. A plain worktree is still allowed. |
| `editorAgentActions` | `false` | **Fix with Agent** and **Ask Agent** in the file editor, sending diff comments from the Changes panel, and sending failing checks or review comments to an agent, are turned off. |
| `remoteWorkspaces` | `false` | **Open Remote Folder…** is turned off, and remote workspaces that are restored or already open do not connect (their row says **Turned off by your organization**). |
| `designMode` | `false` | **Design Mode** in the browser toolbar and `cozzle browser design on` are turned off; a pick made before the policy arrived is not sent. |
| `agentTabInput` | `false` | Agents cannot type into terminal tabs they did not create (`cozzle tab run`, `send`, `clear`); the request card is not offered and the command fails. Tabs they created stay usable. An agent cannot type into the tab it runs in. See [Typing into other tabs](Cozzle-CLI.md#typing-into-other-tabs). |
| `chromiumEngine` | `false` | Browser tabs use the system web view only: the [Chromium engine](Browser.md#chromium-tabs-optional) cannot be chosen, downloaded or used, and the Settings row is locked. If someone had turned it on before the policy arrived, the next start switches it off and the one after that takes it out of the app. |
| `agentContainers` | `"off"` or `"required"` | [Agents in containers](Agent-Containers.md): `"off"` disables **New Agent in Container**; `"required"` starts the worktree agents in a container and makes cozzle's own agent launch (the `claude`, `codex` and other agent commands in cozzle terminals with zsh or bash) refuse to run on the host. A command run another way is not stopped, such as `command claude`, or the second names `agent` (Cursor CLI) and `kiro` (Kiro CLI). Neither are commands in fish and other shells, nor `cursor-agent` and `kiro-cli` in sh. |
| `computerUse` | `"off"`, `"ask"` or `"bypass"` | The most a user may choose for [computer use](Computer-Use.md). `"off"` forbids it. `"ask"` hides **On, without asking**. Any other value counts as `"off"`. It never turns the feature on. |
| `agentLoginConfirm` | `true` | **Ask before agents use saved logins** is forced on; the Settings row is locked. |
| `loginVaultLock` | `"15m"`, `"1h"`, `"4h"` or `"quit"` | Linux and Windows: the longest **Lock saved logins after** a user may choose. `"15m"` fixes the setting at 15 minutes. |
| `auditLog` | `true` or `false` | Forces the [audit log](#audit-log) on or off. |
| `auditLogPath` | absolute path | Where the audit log is written. |

Only the stricter value of a switch is accepted: `"updateCheck": true` and `"agentLoginConfirm": false` in a policy are ignored. `updateHour` is not a switch: it only moves the automatic check to one hour.

We recommend `"computerUse": "off"`, or `"ask"` where people need it. With `"bypass"`, or without the key, a user can let agents use their apps without a confirmation.

An update channel or a pinned version is not a policy key. To control versions, set `updateCheck` to `false` and deploy the version you want with your software distribution tool. `updateCheck` does not stop the download of the optional Chromium engine; `chromiumEngine` does.

### macOS configuration profile

cozzle reads managed preferences for its bundle id `tools.buzzle.cozzle` through CFPreferences. Only keys that macOS reports as forced count, so a value someone writes with `defaults write` is ignored. Deliver them with a configuration profile from your device management service (custom settings for the domain `tools.buzzle.cozzle`), or install the profile below by hand to test.

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>PayloadDisplayName</key><string>cozzle policy</string>
  <key>PayloadIdentifier</key><string>com.example.cozzle.policy</string>
  <key>PayloadType</key><string>Configuration</string>
  <key>PayloadScope</key><string>System</string>
  <key>PayloadUUID</key><string>6F1E8C52-3D0B-4B1C-9C2A-1A2B3C4D5E01</string>
  <key>PayloadVersion</key><integer>1</integer>
  <key>PayloadContent</key>
  <array>
    <dict>
      <key>PayloadType</key><string>tools.buzzle.cozzle</string>
      <key>PayloadIdentifier</key><string>com.example.cozzle.policy.settings</string>
      <key>PayloadUUID</key><string>6F1E8C52-3D0B-4B1C-9C2A-1A2B3C4D5E02</string>
      <key>PayloadVersion</key><integer>1</integer>
      <key>bypassPermissions</key><false/>
      <key>bypassRemovals</key><string>ask</string>
      <key>allowedAgents</key>
      <array><string>claude</string><string>codex</string></array>
      <key>extensions</key><false/>
      <key>userScripts</key><false/>
      <key>savedLogins</key><false/>
      <key>updateCheck</key><false/>
      <key>fanOut</key><integer>2</integer>
      <key>editorAgentActions</key><false/>
      <key>computerUse</key><string>off</string>
      <key>auditLog</key><true/>
      <key>auditLogPath</key><string>/Users/Shared/cozzle-audit/audit.jsonl</string>
    </dict>
  </array>
</dict>
</plist>
```

Replace the identifiers and UUIDs with your own. The values land in `/Library/Managed Preferences/`; you can see them with `defaults read "/Library/Managed Preferences/tools.buzzle.cozzle"`.

### Windows registry

cozzle reads `HKLM\Software\Policies\Buzzle\cozzle` (with `reg query`). Set it with Group Policy preferences or your device management service.

| Value | Type |
|---|---|
| `bypassPermissions`, `extensions`, `userScripts`, `savedLogins`, `updateCheck`, `editorAgentActions`, `remoteWorkspaces`, `designMode`, `agentTabInput`, `chromiumEngine`, `agentLoginConfirm`, `auditLog` | `REG_DWORD` (`0` off, `1` on) |
| `fanOut`, `updateHour` | `REG_DWORD` |
| `allowedAgents` | `REG_MULTI_SZ`, or `REG_SZ` with ids separated by commas |
| `auditLogPath`, `agentContainers`, `bypassRemovals`, `loginVaultLock`, `computerUse` | `REG_SZ` |

```reg
Windows Registry Editor Version 5.00

[HKEY_LOCAL_MACHINE\Software\Policies\Buzzle\cozzle]
"bypassPermissions"=dword:00000000
"bypassRemovals"="ask"
"updateCheck"=dword:00000000
"savedLogins"=dword:00000000
"fanOut"=dword:00000002
"allowedAgents"="claude,codex"
"computerUse"="off"
"auditLog"=dword:00000001
"auditLogPath"="C:\\ProgramData\\cozzle\\audit.jsonl"
```

### Linux policy file

cozzle reads `/etc/cozzle/policy.json`. It uses the file only when both the file and `/etc/cozzle` are owned by root and not writable by group or others; otherwise it ignores the file and logs why.

```sh
sudo mkdir -p /etc/cozzle
sudo tee /etc/cozzle/policy.json >/dev/null <<'EOF'
{
  "bypassPermissions": false,
  "bypassRemovals": "ask",
  "allowedAgents": ["claude", "codex"],
  "updateCheck": false,
  "fanOut": 2,
  "computerUse": "off",
  "auditLog": true,
  "auditLogPath": "/var/log/cozzle/audit.jsonl"
}
EOF
sudo chown -R root:root /etc/cozzle
sudo chmod 755 /etc/cozzle && sudo chmod 644 /etc/cozzle/policy.json
```

The audit log folder must be writable by the user who runs cozzle.

## Audit log

The audit log records what agents do in cozzle, on this computer only. It is off by default. Turn it on in Settings → Agent → **Audit log** (`"auditLog": true`), or force it with the `auditLog` policy.[^audit]

- File: `~/.config/cozzle/audit.jsonl`, or `auditLogPath` (policy first, then user settings). The folder is created with mode 0700 and the file with mode 0600. cozzle does not follow a link at the file's place.
- Rotation: when the file would pass 10 MB it becomes `audit.jsonl.1`, older files move up to `.5`, and the oldest is deleted.
- Nothing is sent anywhere. Ship the file with your log collector.

### Event schema

One JSON object per line:

```json
{"ts":"2026-12-03T09:15:02.123Z","workspace":"/Users/me/src/app","tab":12,"actor":{"kind":"agent","agent":"claude"},"event":"cli","detail":{"args":["browser","fill","e12","redacted"]}}
```

| Field | Meaning |
|---|---|
| `ts` | UTC time, RFC 3339 with milliseconds |
| `workspace` | Workspace root folder, or `null` |
| `tab` | cozzle tab id, or `null` |
| `actor` | `{"kind":"user"}` or `{"kind":"agent","agent":"<id>"}` (the agent running in front of the calling terminal), or `{"kind":"unknown"}` for a command that did not prove its tab |
| `event` | One of the events below |
| `detail` | Event fields |

| `event` | `detail` | When |
|---|---|---|
| `cli` | `args`: the command's words, redacted | Every `cozzle` command sent to the app (permission hooks are logged as `permission.answer` instead) |
| `browser.navigate` | `url` | An agent opens an address (`cozzle browser open`, or a link a terminal program opens) |
| `permission.answer` | `tool`, `answer` (`allow`, `allow_confirm_edits`, `allow_session`, `deny`, `pick`, `allowed_by_mode`), `agent` (subagent type or `null`) | You answer a permission or question card, or cozzle allows a request at once because its agent runs without permission prompts (`allowed_by_mode`). For a plan (`tool` is `ExitPlanMode`), `allow` means that Claude Code goes on by itself: in auto mode, without permission prompts or with edits accepted. `allow_confirm_edits` means that it asks about each edit |
| `cli.approval` | `what` (the command and the setting or subject), `decision` (`allowed_once`, `denied`, `unanswered`) | A `cozzle` command waited for you on the request card, such as a setting change that weakens a safeguard |
| `cli.git` | `command` (such as `git push`) | A `cozzle git` command runs after you allowed it |
| `cli.action` | `action` | A command runs an app action (`cozzle action run`) |
| `tab.input` | `target` (tab id), `kind` (`text`, `keys`, `clear`), `decision` (`own`, `spawned`, `granted`, `allowed_once`, `allowed_tab`, `denied`, `policy`) | An agent types into a terminal tab (`cozzle tab run`, `send`, `clear`); the text is never logged |
| `computer.setting` | `mode` (`off`, `ask`, `bypass`) | You choose a value for computer use in Settings |
| `computer.use` | `app` (bundle id, `null` when refused), `level` (`see`, `control`), `decision` (`allowed`, `allowed_without_asking`, `refused`) | An agent asks for an app with `cozzle computer use` |
| `computer.act` | `app`, `what` (such as `click`), `ok` | An agent looks at or uses the confirmed app. Texts and names of buttons are never logged |
| `computer.end` | nothing | The confirmation ended |
| `mark.ask`, `mark.end` | `mark`, `result` (such as `answered`, `removed`) | A mark asked you something, and how that ended. The question and the answer are never logged |
| `login.fill` | `site` (origin), `account` | A saved login is filled, by you or by an agent |
| `ssh.sign_in` | `login` (name), `destination` (`user@host:port`), `agent` (`true` when an agent opened it) | A terminal, SFTP connection or test signs in with a saved secret. Background sign-ins of a remote folder on Windows are not recorded one by one |
| `ssh.files` | `what` (`ls`, `get`, `put`), `login`, `destination`, `remote` and `local` paths, `existing` (`replace`, `keep-both`, `none`), `decision` (`allowed_once`, `denied`, `unanswered`) | An agent asks to list or copy files with `cozzle ssh` |
| `fanout.start` | `agents`, `started` | **Try with Several Agents…** or `cozzle worktree new --agent` |
| `editor.agent` | `action` (`fix`, `ask`), `agent`, `route` (`session`, `one-shot`), `file`, `lines` | **Fix with Agent** or **Ask Agent** sends code |
| `diff.comments` | `file`, `comments` (count), `route` (`session`) | Diff comments are sent to an agent tab |
| `mark.ask`, `mark.end` | `mark` (number), `result` (`answered`, `cancelled`, `removed`, `left`, `cleared`, `timeout`) | An agent asks on a mark it drew on a page, and the question ends. The question and the answer are never logged |
| `github.send` | `what` (`checks` or `review`), `route` (`session`) | Failing checks or review comments are sent to an agent tab |
| `github.create` | `draft`, `issue` | **Create PR** or `cozzle pr create` |
| `github.merge` | `pr` | A pull request is merged from the Changes panel or with `cozzle pr merge` |
| `issue.start` | `issue`, `agent` | An agent is started from an issue |
| `worktree.merge` | `branch`, `closedOthers` (when others were closed) | A worktree is merged |

### What is never logged

- Passwords, one-time codes and 2FA secrets. Saved-login events name only the site and account.
- Text that is typed or filled: `browser fill` and `browser type` text, `browser eval` scripts, `browser call` arguments, `tab send` and `tab run` text, values of `--text`, `--prompt`, `--run` and of any flag named like a password, secret, token or key. Each becomes `"redacted"`.
- The user info, query and fragment of addresses (`https://host/path` only).
- Code, questions, prompts and the command line of a permission request.

## Proxy and company root certificates

### Terminals

Terminals get the app's environment unchanged, including `HTTPS_PROXY`, `HTTP_PROXY`, `NO_PROXY`, `ALL_PROXY` (and lowercase forms) and `SSL_CERT_FILE`, `NODE_EXTRA_CA_CERTS`, `REQUESTS_CA_BUNDLE`, `CURL_CA_BUNDLE`, `GIT_SSL_CAINFO`. Login shells also read your shell startup files, so values set there work as in any terminal.[^pty-client]

### The app's own requests

cozzle itself sends only the update check, avatar requests and, where a user turned on the optional Chromium engine, its download, all with `curl` (see [Security and privacy](Security-and-Privacy.md#outbound-network-requests)).[^proxy]

- When `HTTPS_PROXY` or `ALL_PROXY` is set, `curl` uses it (and `NO_PROXY`).
- When the app was opened from the Dock without them, cozzle reads the macOS system proxy (`scutil --proxy`) once per run and passes the HTTPS proxy, or else the SOCKS proxy, with `--proxy`, and the bypass list with `--noproxy`. A proxy auto-configuration (PAC) file is not evaluated; set an explicit HTTPS proxy too.
- On macOS, `/usr/bin/curl` checks certificates with the system trust store, so a company root certificate installed in the System keychain (for example by a configuration profile) is trusted. On Windows, `curl.exe` uses the Windows certificate store. On Linux, `curl` uses the distribution's CA bundle, or `CURL_CA_BUNDLE` / `SSL_CERT_FILE` when set.

### Browser tabs

Browser tabs use the system web view, so they follow the operating system's proxy settings (including PAC) and certificate store, not the environment variables.

[^policy]: [src/policy.rs](../../src/policy.rs), [src/settings.rs](../../src/settings.rs)
[^audit]: [src/audit.rs](../../src/audit.rs)
[^proxy]: [src/proxy.rs](../../src/proxy.rs)
[^pty-client]: [src/pty_client.rs](../../src/pty_client.rs)
