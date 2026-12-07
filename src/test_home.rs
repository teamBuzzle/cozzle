//! Tests of code that reads or writes under the user's home (settings, session records, caches).
//! The test runs again in a child process whose HOME and XDG folders point at an empty temporary
//! folder, so it never sees or changes the user's files and no other test shares its environment.

use std::path::PathBuf;
use std::process::Command;

/// Set in the child; its value is the temporary home.
const CHILD: &str = "COZZLE_TEST_HOME";

/// The temporary home when this process is an isolated test's child.
pub(crate) fn home() -> Option<PathBuf> {
    std::env::var_os(CHILD).map(PathBuf::from)
}

/// In the child process, the temporary home to work in. In the parent, runs the child for `test`
/// (the full test path, `concat!(module_path!(), "::name")`), fails when it fails, and returns
/// None so the parent's test body ends there.
pub(crate) fn isolated(test: &str) -> Option<PathBuf> {
    if let Some(home) = home() {
        return Some(home);
    }
    // The harness names tests without the crate.
    let name = test.split_once("::").map_or(test, |(_, rest)| rest);
    let home = std::env::temp_dir().join(format!(
        "cozzle-home-{}-{}",
        name.replace("::", "-"),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("temp dir is writable");
    let home = dunce::canonicalize(&home).expect("just created");
    let out = Command::new(std::env::current_exe().expect("the test binary has a path"))
        .args([name, "--exact", "--test-threads=1", "--nocapture"])
        .env(CHILD, &home)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_RUNTIME_DIR", home.join("run"))
        // No tmux server of the user is ever asked.
        .env("TMUX_TMPDIR", home.join("tmux"))
        .env_remove("TMUX")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
        .env_remove("COZZLE_ADDR")
        .env_remove("COZZLE_TOKEN")
        .output()
        .expect("the test binary runs");
    let _ = std::fs::remove_dir_all(&home);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "isolated {name} failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    None
}
