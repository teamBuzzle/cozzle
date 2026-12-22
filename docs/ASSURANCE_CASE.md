# Assurance case

This document argues that cozzle meets its security requirements: what is protected, from whom, which design principles are applied and which weaknesses are countered by what. Every claim points to code, a rule or a CI job that does it. If a pointer stops being true, this document is wrong and must be fixed in the same change. Process and structure: [ARCHITECTURE.md](ARCHITECTURE.md). User-facing detail: [Security and privacy](wiki/Security-and-Privacy.md) and [Reliability and supply chain](wiki/Reliability-and-Supply-Chain.md).

## Security requirements

1. A file in a repository must never lead to code execution on the user's machine without the user's action.
2. cozzle never reads or stores agent sign-in tokens, and never gives saved browser or SSH passwords to agents. An extension or user script that the user allowed can read what is filled on its pages.
3. Only the local user, and programs the user started in cozzle terminals, can control the app.
4. An update installs only if it was signed by the team and is newer than the running version.
5. cozzle sends nothing out except the requests listed in the wiki; it has no account, server or telemetry.

## Threat model

**Assets**: the user's source code and Git credentials; browser sessions and saved logins; the agents' working permissions; the integrity of the installed program and its updates; the release signing key.

**Actors**

| Actor | Capability | Considered |
|---|---|---|
| Author of a repository the user opens | Controls every file in it, including `.git/config`, `.cozzle/`, `.devcontainer/`, `.claude/` | Yes, main threat |
| Author of a web page, issue, or other content an agent reads | Can write text meant to steer an agent or a page script | Yes |
| Other local user on the same machine | Can connect to sockets, read shared temp folders | Yes |
| Program running as the user inside a cozzle terminal | Inherits the control token | Yes, documented limit (below) |
| Network attacker, a compromised download host, or a hostile SSH server or jump host | Can replace downloads, present another host key or send a fake password prompt | Yes |
| Compromised dependency or contribution | Code that reaches the build | Yes |
| Program running as the user outside cozzle | Can already read the user's files and memory | Out of scope except where cozzle can cheaply resist (see vault) |
| Root or the operating system | Full control | Out of scope |

**Trust boundaries**: listed in [ARCHITECTURE.md](ARCHITECTURE.md#trust-boundaries).

**Known residual risks, stated openly**

- Every program in a cozzle terminal holds the control token, so it can drive browser tabs (`cozzle browser cookies`, `eval`). Run untrusted code outside cozzle ([wiki](wiki/Security-and-Privacy.md#the-cozzle-cli-channel)).
- The rule that agents treat content as data is advice to the agent, not a block. The limits in "Content that agents read" do not depend on it.
- On Linux and Windows, a program running as the user can attach to or watch cozzle; the login vault reduces this but cannot remove it ([wiki](wiki/Security-and-Privacy.md#saved-logins-on-linux-and-windows)). On macOS and Linux, while a saved SSH login's terminal is open, and for up to 10 minutes after its last session ends, a program running as the user can reuse its connection; it does not get the password. On Windows there is no shared connection: background commands take the secret from the vault each time and stop when it locks.
- Release binaries are not signed with an Apple Developer ID or a Windows certificate; checksum signatures and build provenance are the integrity evidence.

## Secure design principles

| Principle | How it is applied | Where |
|---|---|---|
| Least privilege | Project settings accept only an allowlist; container tabs mount only the workspace, drop all capabilities and may only send `hook` and `notify` with a tab-scoped token; one-off agent runs are read-only (`--permission-mode plan`, `--sandbox read-only`); file operations stay inside the workspace root | `src/settings.rs`, `src/container.rs`, `src/ipc.rs` (`scoped_allows`), `src/file_ops.rs` (`check`), [secure-coding.md](../.claude/rules/secure-coding.md) |
| Fail-safe defaults | Audit log, project-level relaxations and extensions are off unless the user or policy turns them on; permission-skipping can only be turned off by a project file; the release stops when the signing key is missing; an unsigned, mismatched or older update is rejected; with no safe folder for host sockets, terminals run inside the app | `src/settings.rs`, `src/audit.rs`, `.github/workflows/release.yml` ("Sign checksums"), `src/update.rs`, [secure-coding.md](../.claude/rules/secure-coding.md) |
| Complete mediation | Every control request is checked for the token before it reaches `commands.rs`; the terminal host demands the token as the first message of each connection; the update is verified before each install, not once | `src/ipc.rs`, `src/pty_proto.rs`, `src/pty_host.rs`, `src/update.rs` |
| Economy of mechanism | Plain loopback TCP and Unix sockets with a shared token instead of an auth framework; `curl` with fixed flags for the three kinds of outbound requests; one hardened git constructor; no network server, account or telemetry | `src/ipc.rs`, `src/avatar.rs`, `src/workspace.rs` (`quiet_git`) |
| Open design | MIT source, public rules (`.claude/rules/`), public CI, signed releases with build provenance verifiable by anyone; security does not rely on hidden code or secrets other than the signing key and per-run tokens | repository, `.github/workflows/`, [Reliability and supply chain](wiki/Reliability-and-Supply-Chain.md) |
| Separation | Terminal host is a separate process from the app; page script world separated from page scripts (macOS); agents in containers; project settings separated from user settings; scoped tokens separated from the main token | `src/pty_host.rs`, `src/browser_world.rs`, `src/container.rs`, `src/settings.rs`, `src/ipc.rs` |
| Input validation | Parsers of outside data (terminal output, git output, language server messages, repository files, agent text) are property-tested and fuzzed to never panic and ignore unknown fields; request and frame size caps (4 MB); ref names and file paths checked before use; favicon size and type checked | `mod prop_tests` in the parsers, `fuzz/`, `tests/fixtures/agents/`, `src/ipc.rs` (`MAX_REQUEST`), `src/pty_proto.rs` (`MAX_FRAME`), `src/git_ops.rs` (`refspec`) |
| Secure defaults for secrets | Tokens come from the operating system random source and are compared in constant time; secrets never reach logs, records or the screen | `src/ipc.rs` (`token`), `src/pty_proto.rs` (`same_token`), `src/audit.rs` (`redact_args`) |

## Countering common weaknesses

| Weakness | Countermeasure | Where |
|---|---|---|
| Command injection through git (CWE-78; hooks, filters, fsmonitor, external diff, ssh command in a repository's config) | Background git calls go through `quiet_git`, which turns those off (`core.hooksPath=/dev/null`, `core.fsmonitor=false`, `core.sshCommand=`, `credential.helper=`, `protocol.allow=never`), blanks every filter, diff driver and hook the config names, reads attributes from an empty tree, fetches no missing objects (`GIT_NO_LAZY_FETCH=1`, an empty `GIT_ALLOW_PROTOCOL`), and does not take a folder inside a repository's files for a repository (`safe.bareRepository=explicit`). When the names cannot be read, the call fails. The automatic fetch stops when the repository itself sets how Git connects. Unit tests check each of these. Full protection needs Git 2.45. Commands run from arguments, not through a shell string | `src/workspace.rs` (`quiet_git` and its tests), `src/git_ops.rs` (`own_connection`) |
| Argument and ref injection (CWE-88) | Ref names are checked with `git check-ref-format`; `+` and `:` are refused for pushes; names starting with `-` are refused; a task given to an agent reaches it as one quoted argument through `COZZLE_PROMPT`, never as shell text, hook or option | `src/git_ops.rs` (`refspec`), `src/worktree.rs` |
| Untrusted repository configuration (CWE-426/829) | Project `.cozzle/settings.json` accepts only allowlisted display settings and refuses symbolic links; shell, commands and link handling come from the user file only; a project's `.claude/settings*.json` hook and statusLine commands are never run; language servers start only after the folder is trusted; `.devcontainer/devcontainer.json` is read only for `image` and `build`; `.cozzle/launch.json` needs approval of the exact command, folder and environment before its first run and again when it changes | `src/settings.rs`, `src/lsp/trust.rs`, `src/container.rs`, `src/dap/config.rs`, [secure-coding.md](../.claude/rules/secure-coding.md) |
| Path traversal and symlink attacks (CWE-22/59) | File rename, delete, paste and replace canonicalize and must stay inside the workspace root, and deletion goes to the Trash; worktree file paths must not contain `..`, `.git` or symbolic links; `file:` pages read only their own folder; the downloads and per-user command folders are created 0700 and refused if not ours | `src/file_ops.rs` (`check`), `src/worktree.rs`, `src/update.rs`, `src/ipc.rs` |
| Misleading image path in terminal output (CWE-73/451) | Nothing is read until the pointer rests on the path or the user opens it; only regular files on local disks, with every link followed and checked first; network shares, automounts, devices and cloud-only files are refused; decoding uses the limits of the image viewer; the preview shows the real name and folder, and is left out for remote programs cozzle knows about | `src/image_path.rs` (`local_file`), `src/term_image.rs` |
| Credential exposure (CWE-200/522) | cozzle never reads agent tokens or key files; saved passwords live in the macOS Keychain or, elsewhere, an Argon2id and ChaCha20-Poly1305 encrypted vault, are filled only on an exact origin match and only while every extension and user script that started in this run has the user's consent to its exact files, as far as cozzle can check (limits: [Security and privacy](wiki/Security-and-Privacy.md)), never returned to agents, and passed only on standard input; SSH secrets go only to the system `ssh` that cozzle started, through its askpass helper, once per connection, after the pinned host key was checked, and a start the user did not click asks first; the vault key is wiped on lock, idle or sleep, and cozzle is non-dumpable on Linux; audit log omits typed text, scripts and URL queries; the Claude plugin and status line files are mode 600 | `src/login_vault.rs`, `src/logins.rs`, `src/ext_consent.rs`, `src/ssh_auth.rs` (`permit`), `src/ssh_askpass.rs`, `src/ssh_logins.rs`, `src/audit.rs`, `src/usage.rs`, [secure-coding.md](../.claude/rules/secure-coding.md) |
| Update tampering and rollback (CWE-345/494) | `SHA256SUMS.txt` is signed with Ed25519; the app verifies the signature against a built-in public key, then the archive hash; the signed file name must carry the advertised version and that version must be newer than the running one; the release workflow refuses to publish unsigned; every release file has GitHub build provenance | `src/update.rs` (`UPDATE_KEY`, tests for rollback), `.github/workflows/release.yml`, [docs/MAINTAINING.md](MAINTAINING.md) |
| Unauthenticated local control (CWE-306/284) | Control channel binds only to `127.0.0.1` on a free port, requires a 48-character random token, caps waiting connections and request size, and the `cozzle` command uses the app file only when folder and file are ours, mode-restricted, not links, and the app is alive; the terminal host uses a mode 700 folder, mode 600 socket and a token | `src/ipc.rs`, `src/pty_proto.rs`, `src/pty_host.rs` |
| Web view abuse (page forging UI messages, navigation to local files) | On macOS cozzle's page script runs in a separate script world with a handler pages cannot reach; elsewhere messages carry a per-tab secret and keys from the page run only tab switching and address focus; only `http`, `https`, `about:` and limited `data:`/`blob:` navigation is allowed; JavaScript dialogs from background tabs are suppressed and show the origin; a page cannot open `file:` | `src/browser_world.rs`, `src/browser.rs`, `src/browser_nav.rs`, `src/js_dialogs.rs` |
| Prompt injection into agents (OWASP LLM01) | The injected guide marks content as data; page tool results carry `untrusted`; hard limits independent of the model: at most 4 agents per request and 8 worktrees per repository, a visible notification for every started task, started agents follow the user's permission setting, one-off runs are read-only | `src/agent_guide.md`, `src/worktree.rs`, `src/webmcp.rs` |
| Destructive Git actions (CWE-693) | Hard reset, force push and branch or tag deletion ask first; force push uses only `--force-with-lease` | `src/git_ops.rs`, `src/graph_view.rs` |
| Vulnerable or malicious dependency (OWASP A06, supply chain) | cargo-deny with RustSec advisories, license allowlist and crates.io-only sources; the terminal engine, which is not a crate, compared with its published advisories (`scripts/engine-advisories.py`) and downloaded by pinned SHA-256; an age limit for the optional Chromium engine; OSV and Scorecard; CodeQL; Dependabot grouped updates that must pass 3-OS CI; third-party actions pinned to full commit hashes; read-only workflow tokens. The optional Chromium engine is one pinned version, checked against a SHA-256 in the source before it is unpacked and again before it is loaded, watched every day for a newer version, and refused for new tabs once it is 60 days old; its pages run in sandboxed helper processes | `deny.toml`, `osv-scanner.toml`, `.github/workflows/`, `.github/dependabot.yml` |
| Malicious contribution | A team member reviews every outside pull request; CI on a first-time contributor's pull request waits for a team member's approval and forks get no secrets; every change needs another team member's approval and green CI; only team members merge; nobody pushes to `main` | `.github/CODEOWNERS`, [CONTRIBUTING.md](../CONTRIBUTING.md), [GOVERNANCE.md](../GOVERNANCE.md), [git-release.md](../.claude/rules/git-release.md) |
| Memory-safety errors (CWE-119/416) | Rust; `unsafe` is limited to platform calls with a `SAFETY` comment where it is used; Clippy with `-D warnings` on three systems | `.github/workflows/ci.yml`, `Cargo.toml` |
| Outbound request leaks (CWE-201) | Only three self-initiated request kinds (avatars, updates, and the Chromium engine after the user chose it), HTTPS only, no sign-in, caps per answer, `~/.curlrc` skipped; update check can be turned off by the user or policy | `src/avatar.rs`, `src/update.rs`, `src/policy.rs` |

## Verification

- `cargo test --release` includes unit tests for the countermeasures above (for example `quiet_git`, symbolic-link refusal in settings, update rollback, token and permission checks in `ipc.rs`) and property tests of the parsers.
- ClusterFuzzLite runs the fuzz targets in `fuzz/` on every pull request (`.github/workflows/cflite_pr.yml`) and weekly on `main` (`cflite_batch.yml`); a crash fails the run. Maintainers can also run them locally (`docs/MAINTAINING.md`).
- CI, CodeQL, cargo-deny and Scorecard run on every change and weekly.
- Security reports are handled privately ([SECURITY.md](../SECURITY.md)); a fixed weakness gets a regression test.

This case is reviewed whenever a feature changes what cozzle reads, runs, stores or sends, as part of the pull request that changes it.
