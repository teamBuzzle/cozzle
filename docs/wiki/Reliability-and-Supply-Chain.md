---
type: Policy
title: "Reliability and supply chain"
description: "Which automated checks run on cozzle's code, dependencies and releases (3-OS build and test, Clippy, cargo-deny with RustSec, CodeQL, OpenSSF Scorecard, Dependabot, signed releases), and how to verify a download."
tags: [security, ci, dependencies, releases]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-12-07T09:00:00Z" }
sources:
  - id: ci
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/ci.yml
    title: ".github/workflows/ci.yml"
  - id: deny
    resource: https://github.com/teamBuzzle/cozzle/blob/main/deny.toml
    title: "deny.toml"
  - id: codeql
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/codeql.yml
    title: ".github/workflows/codeql.yml"
  - id: scorecard
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/scorecard.yml
    title: ".github/workflows/scorecard.yml"
  - id: dependabot
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/dependabot.yml
    title: ".github/dependabot.yml"
  - id: release
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/release.yml
    title: ".github/workflows/release.yml"
  - id: cflite
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/cflite_pr.yml
    title: ".github/workflows/cflite_pr.yml"
  - id: insights
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/security-insights.yml
    title: ".github/security-insights.yml"
---

English | [한국어](Reliability-and-Supply-Chain-ko.md)

# Reliability and supply chain

This page is for people who decide whether cozzle can run on their computers, such as a security team. It lists the automated checks that run on cozzle's code, its dependencies and its releases, and how you can check a download yourself.

Check a downloaded release file:

```sh
gh attestation verify cozzle-v0.20.0-macos-universal.zip -R teamBuzzle/cozzle
```

## On every change

Every push to `main` and every pull request runs these checks. A new push to a pull request cancels its older run; every `main` commit has a run of its own that is never cancelled. One check, `ci`, sums up the others and is the one a merge needs. macOS starts after Linux and cargo-deny passed, because hosted macOS runners are scarce. A job that got no hosted runner is started again on its own.[^ci]

| Check | What it does |
|---|---|
| Build and test | `cargo check` of the shipped programs and every test with `cargo nextest` (release profile, locked dependencies) on macOS, Linux (Ubuntu 24.04) and Windows. On Linux and Windows the tests are built once and run split over parallel jobs; macOS runs the build, Clippy and the tests in one job. Every change runs them, docs included. |
| Clippy | `cargo clippy --all-targets -- -D warnings` on all three systems: any lint warning fails the run. Two style lints are off on purpose, with the reason, in `Cargo.toml`. |
| cargo-deny | Checks every dependency against the RustSec advisory database and the license, ban and source rules in `deny.toml` ([below](#dependency-rules)).[^deny] |
| Coverage | Measures which lines and branches the tests run (cargo-llvm-cov on macOS) and publishes the result to [Codecov](https://codecov.io/gh/teamBuzzle/cozzle). It runs on every push to `main`, not on pull requests, and is a report, not a required check. |
| REUSE | Checks that every file states its copyright and license (`REUSE.toml`, license texts in `LICENSES/`): cozzle is MIT, the vendored `gpui-component` and one vendored agent skill are Apache-2.0, and the texts in `packaging/notices` keep the license of their project. |
| CodeQL | Static analysis of the Rust code. Findings go to the repository's code scanning alerts.[^codeql] |
| Property tests | Part of `cargo test`: random input for the parsers that read outside data (Git output, language server responses, remote URLs, snippets, settings) checks that they never panic and that reading and writing back gives the same text. Fuzz targets for the most exposed parsers live in `fuzz/` and run continuously (see [Every week](#every-week)). |

The workflows use a read-only token unless a job needs more, and every third-party action is pinned to a full commit hash.

main is protected: every change arrives through a pull request that a team member other than its author approves, after these checks pass. New commits need a new approval, and nobody, administrators included, can push to main directly or rewrite it. The release workflow does not push to main either: a release is a tag on a main commit.

## Every week

- The CI checks run again every Monday, so a new RustSec advisory or a toolchain change shows up even when nothing was pushed.[^ci]
- [OpenSSF Scorecard](https://scorecard.dev/viewer/?uri=github.com/teamBuzzle/cozzle) scores the repository's security practices (pinned actions, token permissions, signed releases, dependency updates and more) and publishes the score shown by the README badge.[^scorecard]
- The project holds the [OpenSSF Best Practices](https://www.bestpractices.dev/projects/17648) passing badge, a self-assessment against the Linux Foundation's open source security checklist.
- Dependabot opens grouped update pull requests for Rust crates and GitHub Actions. Each one must pass the 3-system CI before a team member merges it.[^dependabot]
- Continuous fuzzing: [ClusterFuzzLite](https://google.github.io/clusterfuzzlite/) runs the `fuzz/` targets (parsers of terminal output, git remotes, language server positions and snippet files) for a few minutes on every pull request, and for an hour every Sunday on `main`. A crash fails the run.[^cflite]
- [OpenSSF Security Insights](https://github.com/ossf/security-insights): `.github/security-insights.yml` states the project's administrators, security policy, reporting channel, release attestations and security tools in a machine-readable form.[^insights]
- A watch job compares the agent CLIs, the UI and terminal crates and the optional Chromium engine every day with the versions cozzle was tested with, and keeps one issue listing what is newer. Amp publishes several versions a day, so the job compares it again 7 days after its last check.

## Dependency rules

`deny.toml` sets what a dependency may be.[^deny]

- **Advisories.** A crate with a RustSec vulnerability fails the check. Unmaintained or unsound crates fail when cozzle's tree reaches them, and yanked versions are reported. An advisory can only be ignored in `deny.toml` with a written reason and a review date; there are none today.
- **OSV and Scorecard.** `osv-scanner.toml` lists the unmaintained or unsound crates that only gpui, the web view or the Linux GTK and D-Bus stack pull in and that have no fixed version yet, each with a reason, so they do not hide a new finding. cargo-deny still fails on any real vulnerability. One entry is a vulnerability that cozzle has fixed itself: version 5 of the D-Bus library zbus gets no fixed release, so cozzle builds a copy with the fix (`vendor/zbus`). cargo-deny skips that copy, and the OSV check still reports new advisories for it.
- **VEX.** The same list is published as an OpenVEX document, [`docs/vex.openvex.json`](https://github.com/teamBuzzle/cozzle/blob/main/docs/vex.openvex.json), stating for each advisory why cozzle is not affected.
- **Licenses.** Only licenses that can ship inside an MIT program are allowed: MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, CC0, Unlicense, BSL-1.0, MPL-2.0 (file-level, unmodified crates) and CDLA-Permissive-2.0 (the CA certificate list). There are two exceptions, each for one crate: the JetBrains Mono font under OFL-1.1, which allows bundling a font with software, and a bzip2 library under the permissive bzip2-1.0.6, which only the build script of the optional Chromium tabs uses and no program contains.
- **Engine advisories.** The terminal engine (libghostty-vt) is not a crate, so the same required check also compares its pinned commit with the security advisories published for it and for the libraries inside it. It fails when a fix is missing or an advisory cannot be judged, and it runs daily as well and again before a release is published. Advisories that do not concern cozzle are in `engine-advisories.toml`, each with its reason. The check also fails once the optional Chromium engine is 60 days old, and warns two weeks before.
- **Sources.** Crates come only from crates.io. A git dependency must be allowed in `deny.toml` on purpose. Two libraries are not crates. The `ghostty-vt-sys` crate downloads the terminal engine from `release.files.ghostty.org` and stops the build unless its SHA-256 is the one in the crate, which `Cargo.lock` pins. The other is the optional Chromium engine: the build and the app download one pinned version over HTTPS and refuse it unless its SHA-256 is the one in [`src/cef_store.rs`](../../src/cef_store.rs).

## Releases

Each release is built by the release workflow from a tagged commit on macOS, Linux and Windows.[^release]

- cargo-deny runs again on the tagged source before publishing; a release with a known vulnerability or a dependency outside `deny.toml` is not published.
- Every archive, app bundle and package holds cozzle's `LICENSE` and `THIRD-PARTY-NOTICES.txt`, which lists the crates and other components in it with their license texts and copyright lines. `scripts/third-party-notices.py` writes the file from the locked dependencies and fails on a license `deny.toml` does not allow or a missing text. The build then opens each file it made and checks that both are there.
- `SHA256SUMS.txt` is signed with the team's Ed25519 key, and **Update Now** and the install script refuse files that do not match it. See [Update signatures](Security-and-Privacy.md#update-signatures).
- `SHA256SUMS.txt` also has a keyless [Sigstore](https://docs.sigstore.dev) signature, `SHA256SUMS.txt.sigstore.json`, recorded in the public Rekor transparency log. Check it with [cosign](https://github.com/sigstore/cosign), then check the files against the checksums:

  ```sh
  cosign verify-blob SHA256SUMS.txt --bundle SHA256SUMS.txt.sigstore.json \
    --certificate-identity-regexp '^https://github.com/teamBuzzle/cozzle/.github/workflows/release.yml@refs/heads/main$' \
    --certificate-oidc-issuer https://token.actions.githubusercontent.com
  sha256sum -c SHA256SUMS.txt --ignore-missing
  ```
- Every release file has GitHub build provenance, checked with `gh attestation verify` as shown above.
- Every release also has SLSA Build Level 3 provenance, `cozzle-<tag>.intoto.jsonl`. It is made by the [SLSA generic generator](https://github.com/slsa-framework/slsa-github-generator), a reusable workflow that signs the provenance outside this repository's own steps, and it names every other release file by its SHA-256. Check a file with [slsa-verifier](https://github.com/slsa-framework/slsa-verifier):

  ```sh
  slsa-verifier verify-artifact cozzle-v0.20.0-macos-universal.zip \
    --provenance-path cozzle-v0.20.0.intoto.jsonl \
    --source-uri github.com/teamBuzzle/cozzle --source-branch main
  ```
- `cozzle-<tag>.cdx.json` is a [CycloneDX](https://cyclonedx.org) 1.5 SBOM (software bill of materials) of the cozzle crate: every Rust dependency in its tree with version, license and package URL, and the code that is in no crate, such as the terminal engine and the libraries inside it. It is listed in the signed `SHA256SUMS.txt`, so it cannot be swapped without the signature failing.

### Reproducible builds

A release can be rebuilt from its tagged source to the same bytes. The release workflow builds with [`scripts/build-release.sh`](../../scripts/build-release.sh). The script:[^release]

1. Replaces the absolute paths that would otherwise end up in the binaries: the checkout, the cargo home and the target directory become `/cozzle`, `/cargo` and `/target`. This covers Rust and the C code that build scripts compile.
2. Writes the version of the release tag on the checked-out commit into `Cargo.toml` and `Cargo.lock` ([`scripts/set-version.sh`](../../scripts/set-version.sh)). main keeps an older placeholder version.
3. Sets `SOURCE_DATE_EPOCH` to the commit time.
4. On macOS, links without debug notes, so the binary's UUID doesn't depend on where the libraries were built.
5. On Linux, fixes the seed (`CONST_RANDOM_SEED`) that `const-random` uses for the hash keys ahash draws at compile time.
6. On Linux, runs Zig, which builds the Ghostty terminal library there, on one CPU ([`scripts/zig-one-cpu.sh`](../../scripts/zig-one-cpu.sh)). Zig numbers anonymous constants in the order its threads create them, so with several CPUs the symbol names changed from build to build.

The release profile has no debug information, and the archives are packed the same way every time.

| Archive | How it is packed |
|---|---|
| Linux `.tar.gz` | Sorted entries, owner 0, the commit time, no gzip name or time |
| macOS `.zip` | Sorted entries, no extra fields, every file dated at the commit time |

CI checks it: the reproducible job builds `cozzle`, `cozzle-cli` and the container hook twice from a clean target directory and fails if any SHA-256 differs. On macOS the two builds run from copies of the checkout in two different directories with separate cargo homes. On Linux the two builds use the same checkout path and cargo home, which is how the release builds; a local check from another checkout path gave the same bytes too. Two cold release builds take long, so the job runs on every push to `main`, weekly and by hand, not on every pull request.[^ci]

To rebuild a Linux release and compare it, use Ubuntu 24.04 with the packages and Zig version from `release.yml`, check out into the release's path (`/home/runner/work/cozzle/cozzle`, cargo home `/home/runner/.cargo`), and the Rust version the release was built with (`readelf -p .comment cozzle` prints it):

```sh
git clone https://github.com/teamBuzzle/cozzle /home/runner/work/cozzle/cozzle
cd /home/runner/work/cozzle/cozzle
git checkout v0.22.0
rustup default 1.98.0
scripts/build-release.sh
scripts/build-container-hook.sh out x86_64
tar -xzf cozzle-v0.22.0-linux-x86_64.tar.gz
sha256sum target/release/cozzle target/release/cozzle-cli out/cozzle-hook-linux-x86_64 \
  cozzle-v0.22.0-linux-x86_64/cozzle cozzle-v0.22.0-linux-x86_64/cozzle-cli \
  cozzle-v0.22.0-linux-x86_64/cozzle-hook-linux-x86_64
```

On macOS, build with `scripts/build-release.sh --target aarch64-apple-darwin --features chromium-engine`, with `CEF_PATH` set to the folder made by `scripts/chromium-runtime.sh sdk <folder>` (for Intel: `--target x86_64-apple-darwin` without the feature). The release app is signed after the build, and a signature cannot be made again without the key, so remove the signatures and sign both copies again the same ad-hoc way, which leaves only the code to compare:

```sh
cp cozzle.app/Contents/MacOS/cozzle released
lipo released -thin arm64 -output released 2>/dev/null || true
cp target/aarch64-apple-darwin/release/cozzle rebuilt
codesign --remove-signature released rebuilt
codesign --sign - --identifier check released rebuilt
shasum -a 256 released rebuilt
```

The `.dmg` is not reproducible (disk images get a new identifier each time); check the app in the `.zip` instead. Windows builds are not checked for reproducibility yet.

## Report a vulnerability

Report privately through GitHub's private vulnerability reporting, as described in [SECURITY.md](../../SECURITY.md). Only the latest release gets security fixes.

[^ci]: [.github/workflows/ci.yml](../../.github/workflows/ci.yml)
[^deny]: [deny.toml](../../deny.toml)
[^codeql]: [.github/workflows/codeql.yml](../../.github/workflows/codeql.yml)
[^scorecard]: [.github/workflows/scorecard.yml](../../.github/workflows/scorecard.yml)
[^dependabot]: [.github/dependabot.yml](../../.github/dependabot.yml)
[^release]: [.github/workflows/release.yml](../../.github/workflows/release.yml)
[^cflite]: [.github/workflows/cflite_pr.yml](../../.github/workflows/cflite_pr.yml), [.github/workflows/cflite_batch.yml](../../.github/workflows/cflite_batch.yml)
[^insights]: [.github/security-insights.yml](../../.github/security-insights.yml)
