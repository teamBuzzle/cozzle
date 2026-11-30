# Contributing

cozzle is built by the Buzzle team. **We don't accept pull requests from outside the team** — any that are opened are closed automatically. This keeps every change reviewed by the people who answer for the app's security and its privacy promises.

You can still help a lot through issues:

- **Bug report** — something doesn't work as expected.
- **Feature request** — an idea or a change you'd like.
- **Question** — anything about using cozzle. Write in any language you like.

Open one here: https://github.com/teamBuzzle/cozzle/issues/new/choose

## Running a development build (team)

On macOS, run cozzle through `scripts/bundle-dev.sh` (debug) or `scripts/bundle-dev.sh release` instead of `cargo run`. It builds `target/<profile>/cozzle.app` the same way the release workflow does, signs it ad-hoc and opens it, so notifications, permission prompts and the Full Disk Access list show the cozzle name and icon. A bare binary sends no system notifications; its alerts stay in the in-app notification list.

Security vulnerabilities: please report them privately via [Security advisories](https://github.com/teamBuzzle/cozzle/security/advisories/new), not as public issues. See [SECURITY.md](SECURITY.md).
