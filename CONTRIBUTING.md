# Contributing

cozzle is built by the Buzzle team. **Only team members can open pull requests; the repository does not accept them from outside the team.** Issues are how you shape cozzle: a clear issue usually turns into a fix faster than a pull request would.

- **Bug report** — something doesn't work as expected.
- **Feature request** — an idea or a change you'd like.
- **Question** — anything about using cozzle. Write in any language you like.

Open one here: https://github.com/teamBuzzle/cozzle/issues/new/choose

## Why cozzle works this way

cozzle is not an ordinary app. It runs your coding agents next to your terminals, your logged-in browser, your Git credentials and your files. That shapes how we take changes.

- **Every line has an owner who answers for it.** Code in cozzle can reach your shell, your repositories and your browser sessions. A small team that writes and reviews every change itself can stand behind all of it. A change written elsewhere would need the same scrutiny as foreign code, line by line, every time.
- **A smaller attack surface for a tool that holds your keys.** Developer tools are a known target for supply-chain attacks that arrive as helpful-looking contributions. Not merging outside code removes that path entirely, instead of hoping review catches it.
- **The privacy promises stay true.** cozzle has no account, no server and no telemetry, and the README lists every outbound request the app makes. Those promises hold only if every change is checked against them by the people who made them.
- **Issues ship faster than pull requests.** You describe the problem; the team fixes it the way it fits the rest of the app, with tests, all 8 UI languages and the wiki updated in the same change. There is no rebase, review round or waiting for a merge on your side. cozzle often ships several releases a week.
- **One design, not a patchwork.** cozzle follows one set of rules for security, wording, UI and docs (they live in `.claude/rules/`). A single team keeps them consistent.
- **Clean provenance for companies.** All code has one copyright holder and one license, MIT. There are no contributor agreements to track, which keeps adoption simple for organizations that review licenses.
- **Open source stays open.** The MIT license lets you read, audit, build, fork, change and redistribute cozzle. If you need something we won't build, you are free to build it in your fork.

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
