# Contributing

cozzle is built by the Buzzle team, and anyone can contribute. Open an issue to report a bug, ask for a feature or ask a question, or open a pull request with a change.

- **Bug report** — something doesn't work as expected.
- **Feature request** — an idea or a change you'd like.
- **Question** — anything about using cozzle. Write in any language you like.

Open one here: https://github.com/teamBuzzle/cozzle/issues/new/choose

For anything bigger than a small fix, open an issue first so we can agree on the approach before you write the code.

## Pull requests

Anyone can open a pull request. To make one:

1. Fork the repository and make a branch.
2. Make the change. Follow the rules in `.claude/rules/`: no other product names, English for code, comments and docs, UI text in all 8 locales (`locales/*.json`), the wiki in English and Korean and the README in 8 languages when behavior changes, and one unit test for a change with logic.
3. Run `git config core.hooksPath .githooks` once. Then commit and run `scripts/check-push.sh` before each push: it runs Clippy for macOS, Windows and Linux and the tests, and the hook refuses a push it has not passed. The tests run there in the dev profile, which compiles faster; CI runs them in the release profile, and that must pass before a merge. It is written for macOS and Linux; on Windows run `cargo test --release` and `cargo clippy --all-targets -- -D warnings`, and leave the hook out.
4. Open the pull request and fill in the template. The title uses the Conventional Commits format with an English description (`fix(terminal): ...`), because it becomes the squash commit message.
5. Never commit secrets: tokens, keys, passwords or personal data.

What happens next:

- A team member reviews every outside pull request and may ask for changes.
- CI on a first-time contributor's pull request runs only after a team member approves it. Pull requests from forks get no repository secrets.
- Only team members can merge, with a squash merge, after the same checks as for the team's own changes (see [GOVERNANCE.md](GOVERNANCE.md)).
- By opening a pull request you agree that your contribution is licensed under the [MIT license](LICENSE), the same as the rest of cozzle. There is no contributor license agreement to sign.

Security vulnerabilities do not go through pull requests or public issues. Report them privately (see the end of this page).

## Why cozzle works this way

cozzle is not an ordinary app. It runs your coding agents next to your terminals, your logged-in browser, your Git credentials and your files. That shapes how we take changes.

- **Outside code gets careful review.** Code in cozzle can reach your shell, your repositories and your browser sessions. Developer tools are a known target for supply-chain attacks that arrive as helpful-looking contributions, so a team member reads every line of an outside pull request, and nobody outside the team can merge or run CI with secrets.
- **The privacy promises stay true.** cozzle has no account, no server and no telemetry, and the README lists every outbound request the app makes. Every change is checked against those promises, whoever wrote it.
- **One design, not a patchwork.** cozzle follows one set of rules for security, wording, UI and docs (they live in `.claude/rules/`). A pull request is held to the same rules as the team's own changes, and the reviewer will tell you what is missing.
- **Issues first for bigger changes.** A clear issue often turns into a fix quickly, and agreeing on the approach first saves you a rewrite. cozzle often ships several releases a week.
- **Clean provenance for companies.** All contributions are accepted under one license, MIT (inbound equals outbound), with no contributor agreements to track, which keeps adoption simple for organizations that review licenses.
- **Open source stays open.** The MIT license lets you read, audit, build, fork, change and redistribute cozzle. If you need something we won't merge, you are free to keep it in your fork.

## Running a development build (team)

On macOS, run cozzle through `scripts/bundle-dev.sh` (debug) or `scripts/bundle-dev.sh release` instead of `cargo run`. It builds `target/<profile>/cozzle.app` the same way the release workflow does, signs it ad-hoc and opens it, so notifications, permission prompts and the Full Disk Access list show the cozzle name and icon. A bare binary sends no system notifications; its alerts stay in the in-app notification list.

Upgrading the UI and terminal crates, keeping up with agent CLI format changes, merging dependency pull requests, releases and the signing key: see [docs/MAINTAINING.md](docs/MAINTAINING.md).

## Coding standards

- Rust edition 2024. CI runs `cargo clippy --all-targets -- -D warnings` on macOS, Linux and Windows, so any Clippy warning fails the change. Two style lints are allowed on purpose in `Cargo.toml`.
- `cargo fmt` is not run in CI, and rustfmt formatting is not enforced. Match the style of the surrounding code.
- The working rules in `.claude/rules/` apply to every change and are checked in review: security, naming, language (English), testing, UI text and docs (8 languages), and git and release.
- A change with logic leaves one unit test that fails if the logic breaks. `cargo build --release` and `cargo test --release` must pass.
- Dependencies are checked by cargo-deny (`deny.toml`); a new dependency must pass it.

Project governance: [GOVERNANCE.md](GOVERNANCE.md). Plans: [ROADMAP.md](ROADMAP.md). Design and security argument: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/ASSURANCE_CASE.md](docs/ASSURANCE_CASE.md). Behavior in the community: [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).

Security vulnerabilities: please report them privately via [Security advisories](https://github.com/teamBuzzle/cozzle/security/advisories/new), not as public issues. See [SECURITY.md](SECURITY.md).
