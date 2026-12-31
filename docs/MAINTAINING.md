# Maintaining cozzle

For team members. cozzle leans on three things that move fast: the pre-1.0 UI crate `gpui-cn`, the Ghostty terminal engine (`ghostty-vt`, shipped with `gpui-cn`), and the agent CLIs it reads (Claude Code, Codex and the others in `src/agent_cli.rs`). This page lists where each one touches cozzle and what to check when it changes. Every step ends in something you can run.

## Where the rules live

- Working rules (naming, language, security, testing, git and release): `.claude/rules/`. Read them before any change.
- User docs and team policy pages: `docs/wiki/` (English and `*-ko.md`, log in `docs/wiki/log.md`). Releases: `docs/wiki/Releases-and-Versioning.md`.
- Text injected into agents: `src/agent_guide.md`.

## Building and testing locally

| When | Command | Profile |
|---|---|---|
| While you edit | `cargo clippy --all-targets`, `cargo nextest run [name]` | dev: not optimized, compiles much faster, debug assertions on |
| Before a push | `scripts/check-push.sh` | Clippy as in CI, tests in the dev profile |
| Before a merge | `cargo build --release` and `cargo test --release`; CI runs the same tests on macOS, Linux and Windows | release, as shipped |

- Rust is not pinned, so that a new version shows its warnings in CI, at the latest in the weekly run. `scripts/check-push.sh` says so when a newer stable Rust is out than the one it used, because CI may then refuse what passed.
- A change to code that mentions the Chromium engine is also linted with it, as CI does on macOS. That needs no engine files.
- The checks in `scripts/check-push.sh` build incrementally (`CARGO_INCREMENTAL=1`), so a second run compiles only what changed.
- A test that passes in one profile and fails in the other is a bug. Fix it; do not skip it.
- Debug builds read test hooks from the environment (`COZZLE_TEST_INPUT`, `COZZLE_KEYCHAIN_SERVICE` and others); release builds do not contain them. Tests use stand-ins for the Keychain and the settings folder in both profiles.

## Weekly inputs

| What | Where it shows up | What to do |
|---|---|---|
| Dependency updates | Pull requests from `.github/dependabot.yml` every Monday: `ui-engine` (gpui, ghostty, wry), `patches` (other minor and patch bumps), `actions` | See [Dependency pull requests](#dependency-pull-requests) |
| New agent CLI or crate releases | The issue "Upstream updates to verify", kept by `.github/workflows/upstream-watch.yml` | See [When an agent CLI changes](#when-an-agent-cli-changes) and [Upgrading gpui-cn and ghostty-vt](#upgrading-gpui-cn-and-ghostty-vt) |

The watch runs every day and compares the registries with `tests/fixtures/agents/tested-versions.toml`. It never installs or runs a CLI. Run it locally with `python3 scripts/upstream-watch.py`; it prints the issue body, or nothing when there is nothing to verify.

An entry with `every_days` is left out until its `checked` date is that many days old. Amp has `every_days = 7`, because it publishes several versions a day. Every other program is reported on the day it falls behind.

## Upgrading the Chromium engine

The optional Chromium tabs (Apple silicon) use one pinned engine version, and people get Chromium's security fixes only through a cozzle release. The watch runs every day for this reason. cozzle warns when its engine is 35 days old and opens no new tabs with it from 60 days on.

When the engine is 30 days old, the watch also opens the issue "Raise the Chromium engine before it expires" with the last day (`scripts/engine-age.py`).

The required `deny` check and the release use the same limit (`scripts/engine-age.py --check`):

| Day | What happens |
|---|---|
| 30 | The daily watch opens the issue |
| 46 | The check warns on every run |
| 60 | The check fails, and no release is published. A pull request that raises the engine passes |

When something urgent that has nothing to do with the engine must go in after day 60, add `[chromium-engine]` with `postponed_until` (14 days ahead at most) and a `reason` to `engine-advisories.toml` in that pull request. The app still opens no tabs with the old engine.

When "Upstream updates to verify" lists `chromium-engine`:

1. Wait for a `cef` crate of the same version, then raise it in `Cargo.toml` and `Cargo.lock`. `VERSION` in `src/cef_runtime.rs` must match; a test checks it.
2. Download the new `macosarm64_minimal` archive from the official build server and check it against the SHA-1 in the server's index. Set `ARCHIVE`, `ARCHIVE_SHA256`, `TREE_SHA256`, `DOWNLOAD_BYTES`, `DISK_BYTES` and `PUBLISHED` in `src/cef_store.rs`. The comment of `tree_digest` there has the shell command that gives `TREE_SHA256`; run it in the archive's `Release` folder.
3. Run `scripts/check-chromium-engine.sh` and `scripts/check-chromium.sh` with a bundle from `COZZLE_BUNDLE_ID=test.cozzle.check scripts/bundle-dev.sh`. The scripts refuse the normal bundle id, because the app would then use the cookies and site data of the installed cozzle.
   - The last part of `check-chromium.sh` starts the app without cozzle's passkey script. Chromium tabs refuse passkeys twice: in the page (`src/browser_passkeys.js`) and in the engine, with the engine's own filter (`REFUSE_PASSKEYS` in `src/cef_runtime.rs`).
   - The filter is not part of the engine's documented interface, and the engine ignores one it cannot read. When this part fails, read `device/fido/filter.cc` in the source of the new engine version and set the filter again. If it is gone, passkeys are still refused by the script; open an issue to find another way.
4. Raise the version in `tested-versions.toml` and release cozzle: within a week when the release notes list a hole that is being exploited, otherwise within 30 days.

## Dependency pull requests

1. Merge only when the CI workflow (macOS, Linux and Windows) is green on that pull request. A red or missing check is a no, even for a one-line bump.
2. `patches` and `actions`: merge when green.
3. `ui-engine`: treat it as an upgrade. Check it out locally and follow the next section before merging.
4. After merging, `git pull --rebase` locally and run `cargo build --release && cargo test --release`.

## When the terminal engine has a security advisory

The terminal engine (libghostty-vt) is not a crate, so cargo-deny does not see its holes. `scripts/engine-advisories.py` compares the commit in the crate's `GHOSTTY.lock` with the advisories published for the engine and the libraries inside it. It runs in the required `deny` check on every pull request, again before a release is published, and daily in the upstream watch, which keeps the issue "Security advisories for the terminal engine".

1. Read the advisory. If the engine in cozzle is affected, raise `ghostty-vt` (next section) and release: within 60 days, and within a week when the hole is being exploited.
2. If it is not affected, add the id to `engine-advisories.toml` with the engine commit and a reason that names the code or the platform. A pull request approval covers that judgment. After the engine is raised the check fails until each entry has been read again, because its reason describes the older engine.
3. If the check says that it could not read GitHub's advisories, it found nothing out. Run the job again. It never passes without having read them.

## Upgrading gpui-cn and ghostty-vt

The seams, so you know what to read in the upstream changelog:

| Seam | Files |
|---|---|
| Window, elements, input, focus | `src/app.rs`, `src/*_view.rs`, `src/main.rs`, `src/menubar.rs`, `src/shortcuts.rs` |
| Terminal view and colors (`gpui_cn::terminal`) | `src/app.rs`, `src/term_find.rs`, `src/term_link.rs`, `src/term_activity.rs`, `src/ghostty.rs`, `src/theme.rs`, `src/settings.rs` |
| Terminal engine (`ghostty_vt`): shell integration, terminfo, pinned version | `src/pty_client.rs` (the terminal host in `src/pty_host.rs` holds the shells) |
| Browser (`gpui_cn::webview`, `wry`) | `src/browser*.rs` |
| Feature flags | `Cargo.toml` (`gpui-cn` features `ghostty`, `jetbrains-mono`, `webview`; `ghostty-vt` feature `png`) |

Checklist:

- [ ] `cargo build --release` and `cargo test --release` pass (includes `tests/pty_host.rs`).
- [ ] The terminal checks pass: `scripts/check-terminal-scroll.sh`, `scripts/check-terminal-links.sh`, `scripts/check-split-resize.sh`, `scripts/check-background-tabs.sh`.
- [ ] The browser checks pass: `scripts/check-browser-nav.sh`, `scripts/check-browser-visible.sh`, `scripts/check-browser-draw.sh`, `scripts/check-popup.sh`. CI runs the last one on Linux (`.github/workflows/popups-linux.yml`) and its cases for Windows (`.github/workflows/ssh-windows.yml`). `.github/workflows/computer-linux.yml` tries computer use on Linux with `scripts/check-computer-linux.sh`, and `.github/workflows/computer-windows.yml` on Windows. None of these is a required check, so look at them.
- [ ] Terminals survive an app restart (the `cozzle-cli pty-host` path): open a tab, quit, reopen.
- [ ] The CI workflow is green on all three platforms.
- [ ] Raise `gpui-cn` and `ghostty-vt` in `tests/fixtures/agents/tested-versions.toml` to the versions in `Cargo.lock`.

## When an agent CLI changes

cozzle reads these formats. Each has a fixture under `tests/fixtures/agents/` and a `contract_*` test next to its parser:

| Format | Fixture | Parser and test |
|---|---|---|
| Claude Code transcript | `claude-code/session.jsonl`, `claude-code/interrupted.jsonl` | `src/sessions.rs`, `src/usage.rs`, `src/ai_edits.rs`, `src/agent_state.rs` |
| `<config>/sessions/<pid>.json` | `claude-code/session-pid.json` | `src/sessions.rs`, `src/agent_state.rs` |
| Hook payloads (`cozzle-cli agent-hook`) | `claude-code/hooks.jsonl` | `src/agent_state.rs`, `src/agent_ask.rs` |
| statusLine JSON (`cozzle-cli statusline`) | `claude-code/statusline.json` | `src/usage.rs` |
| Subagent transcript and `.meta.json`, team config | `claude-code/subagents/`, `claude-code/team-config.json` | `src/subagents.rs` |
| Message box and the subagent panel below it | `claude-code/panel/*.txt` (screens; only faint text keeps its style) | `src/subagent_panel.rs` |
| `ui.key`, `$.ui.view`, `$.agent.list` and the `action` of a button in Claude Code's [mods API](https://code.claude.com/docs/en/plugins/mods/api) | none: click a running subagent in a session of the new version. It must open without Enter, also while another one is open | `src/open_subagent.js` |
| Program status (OSC 7501) | `claude-code/program-status.txt` | `src/program_status.rs` |
| Prompts on the screen, which the request card answers with keys | `claude-code/prompts/` | `src/agent_ask.rs` |
| Codex rollout and `session_index.jsonl` | `codex/rollout-*.jsonl`, `codex/session_index.jsonl` | `src/sessions.rs`, `src/usage.rs`, `src/ai_edits.rs`, `src/subagents.rs` |
| Codex sub-agent rollout | `codex/subagent/rollout-*.jsonl` | `src/subagents.rs` |
| Gemini CLI, Qwen Code and GitHub Copilot CLI sessions | `gemini/chat.jsonl`, `qwen/chat.jsonl`, `copilot/workspace.yaml` | `src/agent_files.rs` |
| Subagents of Gemini CLI, Qwen Code, GitHub Copilot CLI and OpenCode | `subagents/<agent>/` | `src/subagents/other.rs` |

Every contract test also runs the fixture with an unknown field and unknown records added (`sessions::fixtures::with_unknowns`): parsers must ignore what they do not know, never panic or guess a state.

The session lists of OpenCode, Goose, Crush, Cursor CLI and Aider have no recorded fixture: the tests in `src/agent_files.rs` build the files and tables they read. The rows in `src/agent_cli.rs` hold documented flags and paths with a source link above each.

When a new version is out:

1. Read its changelog (linked from the issue) for changes to transcripts, hooks, statusLine, session files or flags.
2. Compare a real record from the new version with the fixture. Look at keys and types only, for example `jq -c 'keys' <file>`; never copy content.
3. If the format changed, update the fixture first. Use made-up content: paths under `/work/example-app`, made-up ids, no real names, emails, tokens or repository names. Then fix the parser until `cargo test --release contract` passes.
4. For Claude Code, run `python3 scripts/check-claude-keys.py [path to claude]`. It presses the keys of the request card in that version, with a stand-in for the API. Every line must say `ok`. On versions before 2.1.339 the "unsent message" lines fail, since those have no such hint.
5. For a doc-only agent, recheck the flags and paths in its `src/agent_cli.rs` row against the linked docs.
6. Raise the version in `tests/fixtures/agents/tested-versions.toml` in the same commit, and set `checked` to today (UTC) if the entry has one. Close the issue when every row is handled; the next run opens a new one if needed.

For a new Codex version, also check how cozzle passes its guide. It uses `-c developer_instructions=<short note>`, and Codex calls `-c` deprecated. Look at the source of that version ([openai/codex](https://github.com/openai/codex)):

| Question | Where |
|---|---|
| Does `-c` still accept `developer_instructions`? | The list in `codex-rs/utils/cli/src/legacy_fields.rs` |
| Is there an option now that adds instructions for one launch? | `cli/src/main.rs`, `tui/src/cli.rs` and `exec/src/cli.rs` under `codex-rs/` |
| Is `-c` gone, or does the documentation name a replacement? | The release notes and the [configuration page](https://learn.chatgpt.com/docs/config-file/config-advanced) |

Reopen [#102](https://github.com/teamBuzzle/cozzle/issues/102) when Codex removes this way or adds an option for it. The issue also says why a settings profile and `AGENTS.md` don't fit.

## Property tests and fuzzing

Parsers of outside input (terminal output, git output, language server messages, repository files, agent text) must never panic.

- Property tests (`mod prop_tests` next to the code, `proptest`) run with `cargo test --release`. Dig deeper once with `PROPTEST_CASES=30000 cargo test --release prop_tests`. A failure is saved under `proptest-regressions/`; commit that file with the fix so the case runs again.
- Fuzz targets live in `fuzz/` (its own workspace, outside the app build): `program_status` (OSC 7501 in terminal output), `remote_url` (git remotes), `lsp_positions` (server positions on the editor text) and `snippets` (project snippet files). They compile the app's source files with `#[path]`, so a target can only include modules that do not need gpui.
- Run one (needs a nightly toolchain and `cargo install cargo-fuzz`):

  ```sh
  cargo +nightly fuzz run snippets fuzz/corpus/snippets fuzz/seeds/snippets -- -max_total_time=300
  ```

  `fuzz/seeds/` holds the committed starting inputs; `fuzz/corpus/` and `fuzz/artifacts/` stay local. A crash writes `fuzz/artifacts/<target>/crash-*`; replay it with `cargo +nightly fuzz run <target> <file>`, fix the code and add a unit test with that input.
- ClusterFuzzLite runs the targets on every pull request (400 s in total) and weekly on `main` (1 h): `.github/workflows/cflite_pr.yml`, `cflite_batch.yml`, setup in `.clusterfuzzlite/`. A new `fuzz/fuzz_targets/<name>.rs` is picked up automatically; its seeds in `fuzz/seeds/<name>/` must exist (`build.sh` zips them). The corpus is not stored between runs.

## Releases

- Releases are automatic: `.github/workflows/release.yml` runs daily and on `gh workflow run release.yml -R teamBuzzle/cozzle`. Commit types decide the version (`docs/wiki/Releases-and-Versioning.md`).
- Before a manual run: remote `main` is up to date and green. Watch the run until it finishes.
- The release signs `SHA256SUMS.txt` with an ed25519 key. The app (`UPDATE_KEY` in `src/update.rs`) and `scripts/install.sh` (PEM block) hold the public key; the private key exists only in the repository secret `COZZLE_UPDATE_SIGNING_KEY`. A missing secret or a mismatched key stops the release.
- After a release is published, publish the GitHub wiki from its tag: check the tag out in a separate clone, run `python3 .claude/skills/cozzle-wiki/scripts/publish.py docs/wiki <wiki-checkout>` there (first with `--dry-run`), then commit and push the wiki checkout. Update the landing pages in `docs/landing-map.md` too.

### Windows package repository (winget)

The package id is `teamBuzzle.Cozzle` in `microsoft/winget-pkgs`. `packaging/winget/` holds its manifest files, and `scripts/winget-submit.sh` fills in the version, URL, hash and date of a release.

| Part | What it does |
|---|---|
| `.github/workflows/winget.yml` | On a Windows runner: `winget validate`, install the previous release from the manifests, upgrade to the new one while the old program runs, uninstall. Runs on pull requests that touch the manifests and before every submission |
| `winget-check` and `winget` jobs in `release.yml` | After a release is published, run the check and open the pull request upstream (`scripts/winget-submit.sh submit <tag>`) |
| `src/update/install.rs` (`Method::Winget`) | The app updates a winget install with `winget upgrade`. It renames its running files aside first, because winget cannot delete a running program, and leaves a copy of the app in place, so an update that is cut off leaves a cozzle that starts |

- The package is a zip with two portable programs. winget puts them in `%LOCALAPPDATA%\Microsoft\WinGet\Packages\teamBuzzle.Cozzle_*` and makes the `cozzle` and `cozzle-cli` commands. It adds no Start menu entry.
- The secret `WINGET_PKGS_TOKEN` is a classic personal access token with only the `public_repo` scope. It belongs to the account that owns the `winget-pkgs` fork, and that account must have accepted Microsoft's Contributor License Agreement (the CLA bot asks on the first pull request). Prefer a team machine account over a personal one. Without the secret the `winget` job prints a notice and opens nothing.
- The pull request text ticks "Signed the Contributor License Agreement" only when the repository variable `WINGET_CLA_SIGNED` is `true`. Set it once that account has really accepted the agreement: `gh variable set WINGET_CLA_SIGNED -b true -R teamBuzzle/cozzle`. Without it the box stays unticked.
- The script opens nothing while another pull request for the package is open upstream, so a release can be skipped. To submit by hand: `GH_TOKEN=<token> scripts/winget-submit.sh submit vX.Y.Z`.
- Upstream reviews every pull request (automatic validation, then a moderator), so winget can be a few days behind the GitHub release.
- An update that a crash or a shutdown cuts off is repaired in two places. cozzle brings the CLI back at its next start (`finish_cut_off_update`). winget deletes the old files and the commands before it places the new ones; when the computer goes off in that moment, Windows puts the app back at the next sign-in (the value `cozzle-update` under `HKCU\Software\Microsoft\Windows\CurrentVersion\RunOnce`). cozzle deletes the value when the update ends; after a cut-off update, Windows deletes it at that sign-in. The `cozzle` and `cozzle-cli` commands then come back with the next update.
- Known limit: a cozzle that starts while winget works runs from the copy of the app, for example a second cozzle, or one started again right after a crash. winget goes on when cozzle ends, and it can't delete a file in use, so the update fails. By then winget has deleted the two commands and, unless a terminal uses it, the CLI. cozzle puts the CLI back when the update ends or at its next start; the commands come back with the next update.
- Follow-up: the install pages do not mention winget until the package is published. Once `winget show teamBuzzle.Cozzle` finds it, put the wording back in the wiki (EN and KO), the landing pages (`docs/landing-map.md`) and the Windows install section of the 8 READMEs. The issue "Restore winget wording once the package is published" lists the places.

### Trying a change to the release build

Before you merge a change to `release.yml` or to the packaging scripts, push the branch and run its build jobs:

```sh
gh workflow run release.yml -R teamBuzzle/cozzle --ref <branch> -f trial=true
```

It builds, signs ad hoc, packs and checks the files on all three systems with version 0.0.0. It gets no signing secret, makes no tag, artifact or provenance, and publishes nothing. It does not cover what comes after the builds: the SBOM, checksums, signatures and the upload.

### Rotating the update signing key

Rotate only when the key is lost or exposed. Never commit, paste or log the private key.

1. On a trusted machine, make a key pair: `openssl genpkey -algorithm ed25519 -out new-key.pem` (keep it outside any repository, mode 0600).
2. Public key as PEM for `scripts/install.sh`: `openssl pkey -in new-key.pem -pubout`.
3. Raw 32 bytes for `UPDATE_KEY` in `src/update.rs`: `openssl pkey -in new-key.pem -pubout -outform DER | tail -c 32 | xxd -i`.
4. Replace both public keys in one commit.
5. Replace the secret: `gh secret set COZZLE_UPDATE_SIGNING_KEY -R teamBuzzle/cozzle < new-key.pem`, then delete `new-key.pem` securely.
6. Run a release and watch the "Sign checksums" step verify against the new key.
7. Installed apps carry the old public key and refuse releases signed with the new one. Tell users to reinstall with `scripts/install.sh` (say so in the release notes and the wiki). If the old key is still safe, avoid this by first releasing a version that carries the new public key while still signed with the old secret, then switching the secret.

### Linux package repositories

A release carries a `.deb` and an `.rpm` per architecture. A second repository, `teamBuzzle/cozzle-packages`, serves them as signed apt and rpm repositories with GitHub Pages (`https://teambuzzle.github.io/cozzle-packages`). They have been live since 2026-12-27. A release needs no package signing secret: without the key the repositories are skipped and the release still succeeds. Its `finalize` job prints a notice when the site does not answer.

The signing key:

| | |
|---|---|
| Fingerprint | `8860E4F23953A5690FEEE3F724467D7DF2CC1F4B` |
| Expires | 2031-12-26 |
| Users see both in | The 8 READMEs, `docs/wiki/Getting-Started.md`, `Getting-Started-ko.md` and the landing pages. Change them with every new key or expiry date |

| Where | What it does |
|---|---|
| `packaging/linux/nfpm.yaml`, `scripts/package-linux.sh` | Build both packages from the files of the release tar.gz (job `build-linux` in `release.yml`). Dependencies are listed by hand in the config |
| `scripts/package-repo.sh` | Builds the site: `apt/`, `rpm/`, `cozzle.asc`. Signs the apt `Release`, the rpm packages and `repomd.xml` |
| `scripts/package-repo-fetch.sh` | Downloads the packages of the 2 highest versions (`vX.Y.Z` tags only, whatever their dates) and checks them against the signed `SHA256SUMS.txt`. Every release must have exactly the 4 packages named after its tag's version, and the newest must not be older than the `VERSION` the site serves, so after a release is withdrawn publish a higher version. The verified newest version becomes the site's next `VERSION`. Runs in a step without the signing key. Test: `scripts/check-package-repo-fetch.sh` |
| `teamBuzzle/cozzle-packages` `.github/workflows/publish.yml` | Hourly: when a newer release exists, runs the two scripts from cozzle `main` and deploys. Its source is `packaging/linux/repository/publish.yml`; copy changes over by hand. Holds the secrets `COZZLE_PACKAGES_GPG_KEY` and `COZZLE_PACKAGES_GPG_PASSPHRASE` |
| `src/update/install.rs` (`Method::Package`) | The app leaves updates of a package install to apt or dnf |

Why GitHub Pages in a repository of its own:

- It costs nothing and needs no server. apt and dnf only read files over HTTPS, so a static site is enough.
- The signing key stays out of this repository and its release workflow. No token of one repository opens the other: the publish workflow reads public release files, as the Homebrew tap does.
- The packages have to be on the site. apt reads the `Filename` of a package [relative to the repository](https://wiki.debian.org/DebianRepository/Format), and dnf looks for `repodata/` below `baseurl`, while the files of a GitHub release have no folders.
- The [limits of GitHub Pages](https://docs.github.com/en/pages/getting-started-with-github-pages/github-pages-limits) are 1 GB per site and a soft 100 GB of traffic a month. Two releases take about 270 MB. One package is about 34 MB, so 100 GB is about 2,900 installs and updates a month, and each release counts again for everyone who updates. When GitHub writes about the traffic, release less often or move the apt side to a flat repository in release files, which have [no traffic limit](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases).

Notes:

- A release reaches the repositories within about an hour. Until then **Update in Terminal** finds no new version. dnf also keeps its copy of the index for up to 48 hours; the app's command has `--refresh`.
- `yum` on Fedora is dnf. RHEL and its rebuilds are not supported, because nobody has tested cozzle there.
- The rpm files in the repository are signed copies, so their checksums differ from the release files. The `.deb` files are the release files unchanged.
- Supported: the images `scripts/check-linux-packages.sh` installs on (Ubuntu 24.04 and 26.04, Debian 13, Fedora 44 and 45). The floor is glibc 2.39, the build system's version. `scripts/package-linux.sh` refuses programs that need a newer one. Change the wiki and READMEs when the list changes.
- The app offers the upgrade command in a terminal only when the repository file is there under the name in the install steps below (`repository_file` in `src/update/install.rs`). Otherwise it opens the release page.
- Creating the hosting repository (done; only to set it up again), from a cozzle checkout (the `gh` sign-in needs the `workflow` scope):

  ```sh
  dir=$(mktemp -d)
  mkdir -p "$dir/.github/workflows"
  cp packaging/linux/repository/README.md LICENSE "$dir/"
  cp packaging/linux/repository/publish.yml "$dir/.github/workflows/"
  git -C "$dir" init -q -b main
  git -C "$dir" add .
  git -C "$dir" commit -q -m "feat: publish the cozzle apt and dnf repositories"
  gh repo create teamBuzzle/cozzle-packages --public --source "$dir" --push \
    --description "apt and dnf repositories of cozzle"
  gh api -X POST repos/teamBuzzle/cozzle-packages/pages -f build_type=workflow
  ```
- Only organization owners may have write access to `teamBuzzle/cozzle-packages`. Whoever can push a workflow there can use the signing key. Other members read it, which is the organization's default.
- First-time setup of the key (done), once, by the owner, as an admin of `teamBuzzle/cozzle-packages`: `scripts/package-key-setup.sh <new-backup-dir>` (needs `gpg`, `gh` and `openssl`). It creates the key (RSA 4096, 5 years), stores both secrets and writes the backup. Move the backup offline, delete it from the machine, then `gh workflow run publish.yml -R teamBuzzle/cozzle-packages`. Until then the workflow ends green with a notice.
- Renewing before expiry (the fingerprint stays the same). On a trusted machine, in a temporary `GNUPGHOME`:
  1. `gpg --import <backup>/private-key.asc`
  2. `gpg --pinentry-mode loopback --passphrase-file <backup>/passphrase --quick-set-expire <fingerprint> 5y`
  3. `gpg --pinentry-mode loopback --passphrase-file <backup>/passphrase --armor --export-secret-keys <fingerprint> | gh secret set COZZLE_PACKAGES_GPG_KEY -R teamBuzzle/cozzle-packages`
  4. Replace `private-key.asc` in the backup with the same export, delete the temporary folder, and run the publish workflow by hand.
  5. Change the expiry date in the places named above. Tell users: apt users download `cozzle.asc` again to `/etc/apt/keyrings/cozzle.asc`; dnf asks to import the key from `gpgkey` again by itself.
- Rotating after loss or exposure: `scripts/package-key-setup.sh --rotate <new-backup-dir>`, then run the publish workflow by hand and change the fingerprint and the expiry date in the places named above. Every user must fetch the new `cozzle.asc` (dnf users also `rpm -e gpg-pubkey-<old id>`); say so in the release notes and the wiki.
- If the key leaked:
  1. Rotate at once, as above. That replaces both secrets and, with the publish run, everything the site serves.
  2. Find out how it leaked: the workflow runs, the people with write access, and where the backup was.
  3. Publish a security advisory with the old and the new fingerprint and the steps to replace the key. This step matters most. apt and dnf never look for a revocation, so a computer trusts the old key until its user replaces it.
  4. Revoke the old key for everyone who checks by hand: delete the colon before `-----BEGIN` in the backup's `revocation-certificate.asc` (gpg puts it there against accidents), import it next to the old public key, and attach the exported key to the advisory.

  The key alone does not reach anyone. Users also have to download from the attacker, who needs control of the site or of their connection. The key does not sign releases: the app, `scripts/install.sh` and the files on GitHub use the update key.
- Install steps for users, the same as in the wiki. The wiki and the landing pages show the key's fingerprint next to them.

  ```sh
  # Ubuntu 24.04 or later, Debian 13
  sudo install -d -m 0755 /etc/apt/keyrings
  curl -fsSL https://teambuzzle.github.io/cozzle-packages/cozzle.asc | sudo tee /etc/apt/keyrings/cozzle.asc > /dev/null
  sudo tee /etc/apt/sources.list.d/cozzle.sources > /dev/null <<'EOF'
  Types: deb
  URIs: https://teambuzzle.github.io/cozzle-packages/apt
  Suites: stable
  Components: main
  Signed-By: /etc/apt/keyrings/cozzle.asc
  EOF
  sudo apt update && sudo apt install cozzle

  # Fedora 44 or later
  curl -fsSL https://teambuzzle.github.io/cozzle-packages/rpm/cozzle.repo | sudo tee /etc/yum.repos.d/cozzle.repo > /dev/null
  sudo dnf install cozzle
  ```
- Test before changing any of this: `scripts/check-linux-packages.sh [unpacked release dir]` (needs Docker; job `linux-packages` in `ci.yml`). It packages, lints, builds repositories with a throwaway key and installs, upgrades and removes cozzle on Ubuntu, Debian and Fedora images. When a Fedora release reaches end of life, raise the pinned number at the top of the script.
