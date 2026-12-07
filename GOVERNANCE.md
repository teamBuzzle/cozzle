# Governance

cozzle is an open source project (MIT) built by the Buzzle team. This page says who decides what, how decisions are made and how the project continues if someone is unavailable.

## Who decides

- **Maintainer**: Seokhyun Jang ([@devxian96](https://github.com/devxian96)) is the project maintainer and a repository admin. The maintainer has the final say on scope, releases and security handling.
- **Team**: the people with write access to the repository, all on team Buzzle: [@devxian96](https://github.com/devxian96), [@youngmi14](https://github.com/youngmi14), [@Hayoung0708](https://github.com/Hayoung0708) and [@DingX2](https://github.com/DingX2). The list is in [.github/CODEOWNERS](.github/CODEOWNERS). Only team members merge changes.
- **Contributors**: anyone. They open issues and pull requests ([CONTRIBUTING.md](CONTRIBUTING.md)). Contributors are heard, but the team decides what is built and merged.

## How decisions are made

1. A bug, request or question starts as an issue (templates in `.github/ISSUE_TEMPLATE/`). Design discussion happens in the issue. A bigger outside change should have an agreed issue before the pull request.
2. A change is made on a branch (a fork, for contributors) and opened as a pull request. Since 2026-12-07 the repository ruleset requires, for every change to `main`:
   - one approval from a team member other than the author, and a new approval after new commits;
   - green CI (build, test and Clippy on macOS, Linux and Windows, and cargo-deny);
   - squash merge, done by a team member. Nobody pushes to `main` directly; only the release workflow's version commit is exempt.
3. The reviewer checks the change against the rules in `.claude/rules/` (security, naming, language, testing, i18n and docs, git and release).
4. A team member reviews every outside pull request against the same rules. CI on a first-time contributor's pull request runs only after a team member approves it, and pull requests from forks get no repository secrets. If the team declines an outside pull request, the reviewer says why in the pull request. Disagreement between author and reviewer is settled in the pull request. If they do not agree, the maintainer decides.
5. Security reports follow [SECURITY.md](SECURITY.md); they are handled privately, not in public issues.

## Roles and responsibilities

| Role | Who | Responsibilities |
|---|---|---|
| Contributor | Anyone | Open issues and pull requests, follow [CONTRIBUTING.md](CONTRIBUTING.md) and the rules in `.claude/rules/`, license the contribution under MIT. |
| Maintainer | @devxian96 | Scope and direction, final decision in disputes, access to the repository settings, appointing other roles. |
| Team member and reviewer | Everyone with write access | Write changes, review other members' pull requests, triage issues, keep the rules in `.claude/rules/` and the wiki current. Never approve their own change. |
| Release manager | Any team member with write access who runs the release | Checks that remote `main` is up to date and green, starts the release workflow (`workflow_dispatch`; it also runs daily) and watches it until it finishes. The workflow tags, builds macOS, Linux and Windows, signs `SHA256SUMS.txt` with Ed25519 and adds GitHub build provenance. See [docs/MAINTAINING.md](docs/MAINTAINING.md). |
| Security contact | The maintainers (repository admins) | Receive private vulnerability reports through GitHub security advisories, reply within 7 days, aim to fix within 30 days, and publish the advisory ([SECURITY.md](SECURITY.md)). |
| Conduct contact | The maintainer | Handles reports under the [Code of Conduct](CODE_OF_CONDUCT.md). |

Roles are held by people, not fixed to names in code. Changing them is a decision of the maintainer, recorded by updating this file in a pull request.

## Access continuity

The project must not depend on one person. What is needed, and where it stands:

- **Repository admins**: at least two. As of 2026-12-07 the admins are @devxian96 and @DingX2; @youngmi14 and @Hayoung0708 have write access. Either admin can manage the ruleset, secrets, advisories and team membership.
- **Organization owner** (teamBuzzle): devxian96. If the owner is unavailable, the two repository admins can still run the repository, its settings and its releases.
- **Release signing key**: the private Ed25519 key exists in the repository secret `COZZLE_UPDATE_SIGNING_KEY`, and the public key is in `src/update.rs` and `scripts/install.sh`. A GitHub secret cannot be read back, so if the secret is lost or exposed, the key is rotated by the steps in [docs/MAINTAINING.md](docs/MAINTAINING.md#rotating-the-update-signing-key); installed apps then need a reinstall. There is no offline backup, so rotation is the recovery path.
- **Accounts and services**: the release and CI run on GitHub Actions in this repository. Nothing else is required to build or release. Anyone can build and sign their own copy from the MIT-licensed source.
- **If the maintainer is unavailable**: the other admin acts on the maintainer's behalf for repository settings, releases and security reports, and the team members continue review and merging under the same ruleset.

## Bus factor

The code is reviewed by, and known to, four people, and every change already needs a second person, so no change lands without one other person having read it. Admin and release capability sits with two people. The weak points, stated plainly: the signing key has one holder of record (the repository secret) until a backup is documented, and the organization owner list is not recorded here (both marked above).
