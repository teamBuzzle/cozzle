# Security policy

Please report vulnerabilities privately with GitHub's private vulnerability reporting: open the [Security tab](https://github.com/teamBuzzle/cozzle/security) and choose **Report a vulnerability** ([direct link](https://github.com/teamBuzzle/cozzle/security/advisories/new)). Do not open a public issue.

Include what you found, how to reproduce it, and the version or commit you tested. Any language is fine.

## What happens next

- We reply within 7 days to confirm the report.
- We aim to release a fix within 30 days, sooner for an actively exploited issue, and keep you posted on the advisory.
- Once the fixed release is out, we publish a GitHub security advisory and credit you unless you ask us not to.

## Supported versions

Only the [latest release](https://github.com/teamBuzzle/cozzle/releases/latest) (and `main`) gets security fixes. Fixes ship as a new release, and cozzle offers it with **Update Now**.

Advisories in dependencies that do not affect cozzle are listed with the reason in [docs/vex.openvex.json](docs/vex.openvex.json) (OpenVEX).

How the code and its dependencies are checked: [Reliability and Supply Chain](https://github.com/teamBuzzle/cozzle/wiki/Reliability-and-Supply-Chain).

## Sign-in data on your computer

- Saved passwords are in the macOS Keychain, or on Windows and Linux in cozzle's own vault behind a master password.
- Session cookies are the one exception. cozzle saves them so that you stay signed in after a restart: encrypted with DPAPI on Windows and with a key in your keyring on Linux, and in a file with mode 600 and no encryption on macOS. If Windows or your keyring gives no key, cozzle saves nothing.
- The macOS file stays unencrypted on purpose. Our releases have no Apple Developer ID, so with a key in the Keychain macOS would ask for your password after each update, before the first page opens. With a key that only the Secure Enclave can open, macOS wouldn't ask, but little would be gained: cookies with an expiry time stay in the web view's own store, which cozzle doesn't encrypt ([all reasons](https://github.com/teamBuzzle/cozzle/wiki/Security-and-Privacy#session-cookies-on-macos)).
- Whoever gets a copy of the macOS file, for example from a backup that isn't encrypted, can use the sign-ins in it. The same goes for the folder of the optional Chromium tabs, `~/Library/Application Support/cozzle/chromium`. Turn on FileVault and encrypt your backups.
- A sign-out usually reaches the saved copy within 10 seconds. A forced end of cozzle can leave the last seconds out. To leave no sign-in on a shared computer, sign out on the site or clear site data before you quit.
- A program running as you can read these cookies on every system, and so can whoever has a copy of the macOS file or the Chromium folder. Those are known limits, not vulnerabilities; a way to read them from another account or from a copied encrypted file is one, so please report it.

Details: [Security and privacy](https://github.com/teamBuzzle/cozzle/wiki/Security-and-Privacy#session-cookies).

## Who maintains cozzle, and for how long

cozzle is not a weekend project. It is built by the team behind Buzzle, a website builder the team has developed continuously since February 2022: more than 40 months of active development and thousands of commits across its editor, site and server. cozzle is the tool the team uses every day to build Buzzle, so it is maintained because the team depends on it.

- **Fast fixes.** Releases ship several times a week. 28 releases went out in cozzle's first week.
- **Signed updates.** Every release is signed, and the app refuses an update that is not signed or that is older than the installed version.
- **Weekly upstream checks.** Dependency updates and agent CLI changes are checked every week (see [MAINTAINING.md](docs/MAINTAINING.md)).
- **You keep control.** The MIT license lets your organization audit the code, build it, sign it and ship its own copy at any time, and policies can turn off updates and any feature it does not want.
