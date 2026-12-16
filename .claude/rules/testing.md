# Checking and testing rules

- Do not use screen capture (screencapture, ScreenCaptureKit, CGWindowListCreateImage, or asking for screen recording permission). Instead:
  - Check with unit tests, the `COZZLE_TEST_INPUT` state dump (JSON) of a debug build, and logs.
  - When you really need a picture of the screen, use the `shot` feature so the app draws its own frame to a PNG.
- Never stop a cozzle process the user started or its terminal host. This development session may be running inside it. Stop only processes you started, by their pid.
- Test scripts source `scripts/check-lib.sh` so that, even on failure or interruption, they stop the app, web server and that test's terminal host (by the test XDG_RUNTIME_DIR socket) they started. Look for leftovers with `scripts/clean-dev.sh`. check-lib.sh also isolates the app's terminals (explicit `terminalShell`, temp ZDOTDIR and HISTFILE, stub agent CLIs (`claude`, `codex` and the other agents cozzle knows) first on a minimal PATH): write settings with `check_settings` and start the app as `"$bin/cozzle"`, and check it with `scripts/check-isolation.sh`. Send commands to the test app only through `"$app_cli"` from check-lib.sh, never `cozzle-cli` or `$COZZLE_CLI` directly: when the test app has ended, the CLI looks for another running app and would drive the user's.
- Start a test app in the background with an isolated HOME and XDG_RUNTIME_DIR (`open -g -n` or run it directly). Do not bring it to the front.
- Do not commit, push or fetch to a real repository. Use a temporary repository and a local bare remote.
- Do not `--resume` a real Claude session. Do not test sound or the microphone. Do not delete user settings, and do not run `tccutil reset`.
- Take screenshots for the README and wiki with the English UI and a fake example project, and before uploading, look at every image yourself to make sure it has no sensitive information (real paths, emails, tokens, repository names).
- Before a push, `scripts/check-push.sh` must pass (Clippy for macOS, Windows and Linux, the tests, workflow lint). Before saying you are done, `cargo build --release` and `cargo test --release` must pass too.
- A test waits for a condition, never for a time: use `test_ui::wait_until` or a loop up to `LIMIT` (60 s, reached only by a hang). Never assert that something on the real clock has not finished yet; a busy machine makes it fail. A flaky test is a bug to fix, also when the CI retry hides it. Say so for anything you could not check in the app yourself.
