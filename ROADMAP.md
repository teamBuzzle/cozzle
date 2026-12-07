# Roadmap

This is intent for roughly the next 12 months, not a promise or a schedule. It lists only what the repository shows as ongoing or as a known gap. Priorities follow issues and the team's own daily use of cozzle. Release notes and the [changelog](CHANGELOG.md) say what actually shipped.

## Ongoing

- **Keep up with fast-moving inputs**: weekly dependency pull requests, the pre-1.0 UI crate `gpui-cn`, the Ghostty terminal engine and the formats of the agent CLIs cozzle reads (Claude Code, Codex and the others). See [docs/MAINTAINING.md](docs/MAINTAINING.md).
- **Security and supply chain**: keep CI (Clippy, cargo-deny, CodeQL, Scorecard), property tests and fuzz targets passing; keep signed releases with build provenance; work toward the OpenSSF Best Practices silver level, which this governance and assurance documentation is part of.
- **Frequent releases**: continue the automatic release flow and keep the wiki, README (8 languages) and UI text in 8 languages in step with each change.

## Known gaps we may close

These come from the limitations the wiki lists ([FAQ](docs/wiki/FAQ.md#known-limitations), [Platform support](docs/wiki/Platform-Support.md)). Listing a gap is not a commitment to close it.

- Linux and Windows are built and tested on every change but used daily only on macOS. Windows terminals do not survive an app restart because there is no terminal host there.
- Some features exist on macOS only: the saved-login request card, browser JavaScript dialogs shown by cozzle, extensions (macOS 15.4 or later) and the menu bar.
- Passkeys need a build with Apple's passkey entitlement, which current releases do not have.
- Editor and Git graph limits (file size, 1,000 commits, 8 lanes) and the other items in the FAQ list.

## Not planned

- An account, a server or telemetry: cozzle has none ([Security and privacy](docs/wiki/Security-and-Privacy.md)).
- Accepting outside pull requests ([CONTRIBUTING.md](CONTRIBUTING.md)).
- Remote control of agents from phones or other networks ([Security and privacy](docs/wiki/Security-and-Privacy.md#no-remote-control-from-phones)).

To suggest something, open an [issue](https://github.com/teamBuzzle/cozzle/issues/new/choose).
