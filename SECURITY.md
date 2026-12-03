# Security policy

Please report vulnerabilities privately through [GitHub security advisories](https://github.com/teamBuzzle/cozzle/security/advisories/new). Do not open a public issue.

Include what you found, how to reproduce it, and the version or commit you tested. Any language is fine.

Only the latest `main` is supported.

## Who maintains cozzle, and for how long

cozzle is not a weekend project. It is built by the team behind Buzzle, a website builder the team has developed continuously since February 2022: more than 40 months of active development and thousands of commits across its editor, site and server. cozzle is the tool the team uses every day to build Buzzle, so it is maintained because the team depends on it.

- **Fast fixes.** Releases ship several times a week. 28 releases went out in cozzle's first week.
- **Signed updates.** Every release is signed, and the app refuses an update that is not signed or that is older than the installed version.
- **Weekly upstream checks.** Dependency updates and agent CLI changes are checked every week (see [MAINTAINING.md](docs/MAINTAINING.md)).
- **You keep control.** The MIT license lets your organization audit the code, build it, sign it and ship its own copy at any time, and policies can turn off updates and any feature it does not want.
