//! Local audit log: one JSON event per line, for an organization to ship to its log system.
//! Off unless the user turns it on or a policy forces it. Never records secrets: typed text,
//! scripts and URL queries are left out (see `redact_args`, `clean_url`).

use std::cell::RefCell;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Value, json};

/// Rotation: the file moves to `.1` when it would pass this size, keeping `KEEP` old files.
const MAX_BYTES: u64 = 10 * 1024 * 1024;
const KEEP: usize = 5;
/// Longest argument kept; longer ones are cut so a pasted blob does not fill the log.
const MAX_ARG: usize = 200;
const REDACTED: &str = "redacted";

/// Where events go; `None` while the log is off.
static TARGET: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Applies the effective settings (policy already applied).
pub fn configure(settings: &crate::settings::Settings) {
    let path = settings.audit_log.then(|| {
        settings
            .audit_log_path
            .as_ref()
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(default_path)
    });
    *TARGET.lock().unwrap_or_else(|e| e.into_inner()) = path.flatten();
}

fn default_path() -> Option<PathBuf> {
    Some(crate::settings::config_dir()?.join("audit.jsonl"))
}

thread_local! {
    /// Actor and tab of the `cozzle` command being handled, so events it causes name the agent.
    static CALLER: RefCell<Option<(Value, Option<usize>)>> = const { RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// What tests read back, whether the log is on or not.
    pub static RECORDS: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}

/// Set while the app handles one `cozzle` command; `None` afterwards (user actions).
pub fn set_caller(caller: Option<(Value, Option<usize>)>) {
    CALLER.set(caller);
}

/// Runs `f` for a command whose turn is over, such as after the user's answer. Its events name that caller.
pub fn acting<R>(caller: (Value, Option<usize>), f: impl FnOnce() -> R) -> R {
    let before = CALLER.replace(Some(caller));
    let out = f();
    CALLER.set(before);
    out
}

/// Who sent the command that runs now; `None` outside of one.
pub fn command_actor() -> Option<Value> {
    CALLER.with_borrow(|c| c.as_ref().map(|(actor, _)| actor.clone()))
}

/// The current actor and tab: the command's caller, or the user.
pub fn caller() -> (Value, Option<usize>) {
    CALLER.with_borrow(|c| c.clone()).unwrap_or_else(|| (actor(None), None))
}

/// Records an event for whoever acts now (see `caller`).
pub fn event(workspace: Option<&Path>, event: &str, detail: Value) {
    let (actor, tab) = caller();
    record(workspace, tab, actor, event, detail);
}

/// Who did it: the user, or an agent from the `agent_cli` table.
pub fn actor(agent: Option<&str>) -> Value {
    match agent {
        Some(id) => json!({ "kind": "agent", "agent": id }),
        None => json!({ "kind": "user" }),
    }
}

/// Appends one event when the log is on. `detail` must already be free of secrets.
pub fn record(workspace: Option<&Path>, tab: Option<usize>, actor: Value, event: &str, detail: Value) {
    #[cfg(test)]
    RECORDS.with_borrow_mut(|all| all.push(json!({ "tab": tab, "actor": actor, "event": event, "detail": detail })));
    let target = TARGET.lock().unwrap_or_else(|e| e.into_inner());
    let Some(path) = target.as_ref() else {
        return;
    };
    let line = json!({
        "ts": now_rfc3339(),
        "workspace": workspace.map(|p| p.to_string_lossy()),
        "tab": tab,
        "actor": actor,
        "event": event,
        "detail": detail,
    })
    .to_string();
    // The lock stays held while writing so rotation and appends do not interleave.
    if let Err(e) = append(path, &line) {
        eprintln!("cozzle: audit log {}: {e}", path.display());
    }
}

fn append(path: &Path, line: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        create_private_dir(dir)?;
    }
    let len = fs::symlink_metadata(path).map_or(0, |m| m.len());
    if len > 0 && len + line.len() as u64 + 1 > MAX_BYTES {
        rotate(path);
    }
    let mut options = fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        // A planted link must not redirect the log into another file.
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let mut file = options.open(path)?;
    file.write_all(format!("{line}\n").as_bytes())
}

fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// `log` → `log.1` → … → `log.KEEP`; the oldest is dropped.
fn rotate(path: &Path) {
    let numbered = |n: usize| PathBuf::from(format!("{}.{n}", path.display()));
    let _ = fs::remove_file(numbered(KEEP));
    for n in (1..KEEP).rev() {
        let _ = fs::rename(numbered(n), numbered(n + 1));
    }
    let _ = fs::rename(path, numbered(1));
}

/// Arguments of a `cozzle` command as they go into the log. An allowlist: the command and
/// subcommand, flag names, values of flags known to be harmless, and positional words that are
/// element refs, numbers, `self`, a cleaned address for `browser open`, or a known keyword.
/// Everything else becomes "redacted", so new commands or free text never leak by default.
pub fn redact_args(args: &[String]) -> Vec<String> {
    const SAFE_FLAGS: &[&str] = &[
        "tab", "agent", "direction", "timeout", "max", "lines", "limit", "scope", "count", "pane",
        "index",
    ];
    const KEYWORDS: &[&str] = &[
        "top", "bottom", "up", "down", "left", "right", "fit", "mobile", "tablet", "pc", "tv",
        "accept", "dismiss", "list", "box", "highlight", "rect", "ellipse", "arrow", "line",
        "clear", "terminal", "browser", "graph", "self", "on", "off",
    ];
    let plain = |a: &str| !a.is_empty() && a.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
    // Commands whose second word is a subcommand; for the others it is already user text.
    const WITH_SUB: &[&str] = &[
        "browser", "tab", "worktree", "settings", "git", "workspace", "panel", "agent", "debug", "files", "language",
        "update", "notifications", "action", "computer",
    ];
    let with_sub = args.first().is_some_and(|c| WITH_SUB.contains(&c.as_str()));
    let opens = args.first().map(String::as_str) == Some("browser")
        && args.get(1).map(String::as_str) == Some("open");
    // Subcommands whose operands are typed or sent text: an OTP or PIN is all digits, so
    // there only element refs survive. Commands without a subcommand take free text too.
    const TEXT_SUBS: &[&str] = &[
        "fill", "type", "press", "eval", "call", "select", "dialog", "find", "send", "run",
        "rename", "new", "ask", "watch", "unwatch", "break", "copy", "move", "trash", "reveal", "replace",
        "use", "menu", "wait", "click", "check", "uncheck", "draw",
    ];
    let free_text = !with_sub || args.get(1).is_some_and(|s| TEXT_SUBS.contains(&s.as_str()));
    let mut out = Vec::with_capacity(args.len());
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if let Some(flag) = a.strip_prefix("--") {
            let (name, value) = match flag.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (flag, None),
            };
            let safe = SAFE_FLAGS.contains(&name);
            match value {
                Some(v) => out.push(format!("--{name}={}", if safe { v } else { REDACTED })),
                // A sentence after `--` is text, not an option.
                None if a.contains(char::is_whitespace) => out.push(REDACTED.to_owned()),
                None => {
                    out.push(a.clone());
                    // A following non-flag word is this flag's value (or, for a switch, a
                    // positional word): keep it only for a harmless flag.
                    if let Some(next) = args.get(i + 1).filter(|n| !n.starts_with("--")) {
                        out.push(if safe { next.clone() } else { REDACTED.to_owned() });
                        i += 1;
                    }
                }
            }
        } else if (i == 0 || (i == 1 && with_sub)) && plain(a) {
            out.push(a.clone());
        } else if opens && i == 2 {
            out.push(clean_url(a));
        } else if is_ref(a)
            || (!free_text && (a.parse::<u64>().is_ok() || KEYWORDS.contains(&a.as_str())))
            || (free_text && with_sub && i == 2 && is_target(&args[0], a))
            // The setting's name.
            || (i == 2 && args[0] == "settings" && a.bytes().all(|b| b.is_ascii_alphabetic() || b == b'.'))
        {
            out.push(a.clone());
        } else {
            out.push(REDACTED.to_owned());
        }
        i += 1;
    }
    out
}

/// The first operand of a text subcommand may name what it acts on: a tab number or `self`.
fn is_target(cmd: &str, a: &str) -> bool {
    cmd == "tab" && (a == "self" || a.parse::<u64>().is_ok())
}

fn is_ref(a: &str) -> bool {
    a.len() > 1 && a.starts_with('e') && a[1..].bytes().all(|b| b.is_ascii_digit())
}

fn clip(a: &str) -> String {
    a.chars().take(MAX_ARG).collect()
}

/// A URL without user info, query or fragment, where tokens tend to live.
pub fn clean_url(url: &str) -> String {
    let cut = url.find(['?', '#']).map_or(url, |i| &url[..i]);
    let cut = match cut.split_once("://") {
        Some((scheme, rest)) => {
            let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
            format!("{scheme}://{host}{path}")
        }
        None => cut.to_owned(),
    };
    clip(&cut)
}

/// UTC time as `2026-12-03T09:15:02.123Z`.
fn now_rfc3339() -> String {
    rfc3339(std::time::SystemTime::now())
}

pub fn rfc3339(at: std::time::SystemTime) -> String {
    let d = at
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = d.as_secs();
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60,
        d.subsec_millis()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn redacts_typed_text_and_secret_flags() {
        assert_eq!(
            redact_args(&argv(&["browser", "fill", "e12", "hunter2"])),
            ["browser", "fill", "e12", "redacted"]
        );
        assert_eq!(
            redact_args(&argv(&["browser", "type", "my", "secret"])),
            ["browser", "type", "redacted", "redacted"]
        );
        assert_eq!(
            redact_args(&argv(&["browser", "eval", "document.cookie"])),
            ["browser", "eval", "redacted"]
        );
        assert_eq!(redact_args(&argv(&["debug", "eval", "x", "*", "2"])), ["debug", "eval", "redacted", "redacted", "redacted"]);
        assert_eq!(redact_args(&argv(&["debug", "status"])), ["debug", "status"]);
        assert_eq!(redact_args(&argv(&["debug", "watch", "x", "2"])), ["debug", "watch", "redacted", "redacted"]);
        assert_eq!(redact_args(&argv(&["files", "trash", "secret.txt"])), ["files", "trash", "redacted"]);
        assert_eq!(
            redact_args(&argv(&["settings", "set", "browser.startPage", "https://a.example"])),
            ["settings", "set", "browser.startPage", "redacted"]
        );
        assert_eq!(
            redact_args(&argv(&["x", "--token", "abc", "--api-key=zzz", "--password-stdin", "--tab", "3"])),
            ["x", "--token", "redacted", "--api-key=redacted", "--password-stdin", "--tab", "3"]
        );
        assert_eq!(
            redact_args(&argv(&["browser", "open", "https://u:p@example.com/a?code=1#x"])),
            ["browser", "open", "https://example.com/a"]
        );
        assert_eq!(
            redact_args(&argv(&["worktree", "new", "--agent", "claude", "--prompt", "do it"])),
            ["worktree", "new", "--agent", "claude", "--prompt", "redacted"]
        );
        assert_eq!(
            redact_args(&argv(&["tab", "send", "self", "export", "A=1"])),
            ["tab", "send", "self", "redacted", "redacted"]
        );
        // Free text of commands the old per-command list missed is redacted too.
        assert_eq!(
            redact_args(&argv(&["notify", "deploy key is abc123"])),
            ["notify", "redacted"]
        );
        assert_eq!(
            redact_args(&argv(&["tab", "rename", "4", "prod db"])),
            ["tab", "rename", "4", "redacted"]
        );
        assert_eq!(redact_args(&argv(&["search", "sk-live"])), ["search", "redacted"]);
        for (line, kept) in [
            (&["computer", "use", "Notes", "--reason", "my secret"][..], &["computer", "use", "redacted", "--reason", "redacted"][..]),
            (&["computer", "fill", "e3", "482913"], &["computer", "fill", "e3", "redacted"]),
            (&["computer", "type", "hunter2"], &["computer", "type", "redacted"]),
            (&["computer", "click", "text:Bank 1234"], &["computer", "click", "redacted"]),
            (&["computer", "draw", "box", "e3", "--ask", "Which account?"], &["computer", "draw", "redacted", "e3", "--ask", "redacted"]),
        ] {
            assert_eq!(redact_args(&argv(line)), kept);
        }
        // A numeric code typed or sent as text is a secret, not a count.
        assert_eq!(
            redact_args(&argv(&["browser", "fill", "e3", "482913"])),
            ["browser", "fill", "e3", "redacted"]
        );
        assert_eq!(redact_args(&argv(&["browser", "type", "1234"])), ["browser", "type", "redacted"]);
        assert_eq!(
            redact_args(&argv(&["tab", "send", "2", "9911"])),
            ["tab", "send", "2", "redacted"]
        );
        assert_eq!(redact_args(&argv(&["notify", "4321"])), ["notify", "redacted"]);
        assert_eq!(
            redact_args(&argv(&["browser", "scroll", "bottom", "--tab", "2"])),
            ["browser", "scroll", "bottom", "--tab", "2"]
        );
    }

    #[test]
    fn rotates_by_size_and_keeps_private_mode() {
        let dir = std::env::temp_dir().join(format!("cozzle-audit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("sub/audit.jsonl");
        append(&path, "first").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // Make the file look full, then the next append rotates it.
        fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(MAX_BYTES).unwrap();
        append(&path, "second").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "second\n");
        assert_eq!(fs::metadata(format!("{}.1", path.display())).unwrap().len(), MAX_BYTES);
        for _ in 0..KEEP + 2 {
            fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(MAX_BYTES).unwrap();
            append(&path, "more").unwrap();
        }
        assert!(Path::new(&format!("{}.{KEEP}", path.display())).exists());
        assert!(!Path::new(&format!("{}.{}", path.display(), KEEP + 1)).exists());
        fs::remove_dir_all(&dir).ok();
    }

    /// Tests that turn the log on wrote into the user's own one.
    #[test]
    fn the_default_path_in_tests_is_never_the_users() {
        assert_eq!(default_path().unwrap(), crate::settings::test_dir().join("audit.jsonl"));
    }

    #[test]
    fn formats_utc_time() {
        let t = now_rfc3339();
        assert_eq!(t.len(), 24);
        assert!(t.ends_with('Z') && t.as_bytes()[10] == b'T');
    }
}
