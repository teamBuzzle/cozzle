//! Local audit log: one JSON event per line, for an organization to ship to its log system.
//! Off unless the user turns it on or a policy forces it. Never records secrets: typed text,
//! scripts and URL queries are left out (see `redact_args`, `clean_url`).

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
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".config/cozzle/audit.jsonl"))
}

/// Actor and tab of the `cozzle` command being handled, so events it causes name the agent.
static CALLER: Mutex<Option<(Value, Option<usize>)>> = Mutex::new(None);

/// Set while the app handles one `cozzle` command; `None` afterwards (user actions).
pub fn set_caller(caller: Option<(Value, Option<usize>)>) {
    *CALLER.lock().unwrap_or_else(|e| e.into_inner()) = caller;
}

/// The current actor and tab: the command's caller, or the user.
pub fn caller() -> (Value, Option<usize>) {
    CALLER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_else(|| (actor(None), None))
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

/// Arguments of a `cozzle` command as they go into the log. Text that may hold secrets
/// (typed or filled text, scripts, prompts, flag values named like secrets) becomes "redacted".
pub fn redact_args(args: &[String]) -> Vec<String> {
    let word = |i: usize| args.get(i).map(String::as_str);
    // Index of the first free-text word, by command.
    let text_from = match (word(0), word(1)) {
        (Some("browser"), Some("fill" | "call")) => Some(3),
        (Some("browser"), Some("type" | "eval")) => Some(2),
        (Some("tab"), Some("send" | "run")) => Some(3),
        (Some("ask"), _) => Some(1),
        _ => None,
    };
    let secret_flag = |a: &str| {
        let name = a.trim_start_matches('-').split('=').next().unwrap_or("").to_ascii_lowercase();
        a.starts_with("--")
            && (["password", "secret", "token", "key", "otp"]
                .iter()
                .any(|s| name.contains(s))
                || ["text", "prompt", "run"].contains(&name.as_str()))
    };
    let mut out = Vec::with_capacity(args.len());
    let mut hide_next = false;
    let mut positional = 0;
    for a in args {
        if hide_next {
            out.push(REDACTED.to_owned());
            hide_next = false;
            continue;
        }
        if a.starts_with("--") {
            if secret_flag(a) {
                match a.split_once('=') {
                    Some((flag, _)) => out.push(format!("{flag}={REDACTED}")),
                    None => {
                        out.push(a.clone());
                        // Boolean flags such as `--password-stdin` carry no value.
                        hide_next = !a.ends_with("-stdin");
                    }
                }
            } else {
                out.push(clip(a));
            }
            continue;
        }
        let hidden = text_from.is_some_and(|from| positional >= from);
        positional += 1;
        out.push(if hidden {
            REDACTED.to_owned()
        } else if a.contains("://") {
            clean_url(a)
        } else {
            clip(a)
        });
    }
    out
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
    let d = std::time::SystemTime::now()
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

    #[test]
    fn formats_utc_time() {
        let t = now_rfc3339();
        assert_eq!(t.len(), 24);
        assert!(t.ends_with('Z') && t.as_bytes()[10] == b'T');
    }
}
