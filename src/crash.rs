//! Local crash and hang reports. Nothing is sent anywhere: the next launch tells the user, who can
//! attach a file to an issue themselves.
//!
//! The panic hook writes synchronously, so it also covers panics that end in an abort
//! (`panic_cannot_unwind` in an `extern "C"` callback): the hook runs before the abort.
//! Native crashes (signals, foreign code faults) are not caught; the OS crash report covers those.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
#[cfg(target_os = "macos")]
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Reports kept in the folder; older ones are removed at app launch.
const KEEP: usize = 20;
/// The UI thread counts as hung after this long without a tick.
const HANG_AFTER: Duration = Duration::from_secs(5);
const PREFIX: &str = "cozzle-";
/// Start of the name of an input record (`term_activity::write_input_log`).
pub const INPUT_LOG: &str = "input-tab-";
/// Input records older than this are removed at app launch.
const INPUT_LOG_FOR: Duration = Duration::from_secs(24 * 60 * 60);
/// Name of the newest report the user was already told about.
const SEEN: &str = "last-seen";

/// Resolved once at install, so the hook reads no environment (that takes a lock).
static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
static PROCESS: OnceLock<&'static str> = OnceLock::new();

/// The report folder: `~/Library/Logs/cozzle` (macOS), `%LOCALAPPDATA%\Cozzle\Logs` (Windows),
/// `$XDG_STATE_HOME/cozzle/logs` or `~/.local/state/cozzle/logs` (Linux).
pub fn dir() -> Option<PathBuf> {
    DIR.get_or_init(resolve_dir).clone()
}

fn resolve_dir() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        Some(var("HOME")?.join("Library/Logs/cozzle"))
    } else if cfg!(windows) {
        Some(var("LOCALAPPDATA")?.join("Cozzle").join("Logs"))
    } else {
        let state = var("XDG_STATE_HOME").or_else(|| Some(var("HOME")?.join(".local/state")))?;
        Some(state.join("cozzle/logs"))
    }
}

/// Installs the panic hook ahead of the default one. `process` names the binary role in the report.
pub fn install(process: &'static str) {
    let _ = PROCESS.set(process);
    let _ = dir();
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        write_panic(info);
        default(info);
    }));
}

fn write_panic(info: &std::panic::PanicHookInfo<'_>) {
    // A second panic on another thread while one is being written only gets the default hook.
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    let message = info
        .payload()
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
        .unwrap_or("(non-string payload)");
    let location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_default();
    let thread = std::thread::current();
    let body = format!(
        "thread: {}\nmessage: {message}\nlocation: {location}\n\nbacktrace:\n{}\n",
        thread.name().unwrap_or("(unnamed)"),
        std::backtrace::Backtrace::force_capture()
    );
    write_report("panic", &body);
    BUSY.store(false, Ordering::Release);
}

/// Writes a report and returns its path. Every error is ignored: this runs inside the panic hook.
pub fn write_report(kind: &str, body: &str) -> Option<PathBuf> {
    let dir = dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    let secs = now_secs();
    let process = PROCESS.get().copied().unwrap_or("app");
    let name = file_name(secs, std::process::id(), process, kind);
    let path = dir.join(name);
    let text = format!("{}{body}", header(kind, secs, process));
    let mut file = std::fs::File::create(&path).ok()?;
    file.write_all(text.as_bytes()).ok()?;
    let _ = file.sync_all();
    Some(path)
}

/// `write_report` for the UI thread, which must not wait for the disk.
#[cfg(target_os = "macos")]
pub fn write_report_in_background(kind: &'static str, body: String) -> std::io::Result<JoinHandle<Option<PathBuf>>> {
    std::thread::Builder::new().name("cozzle-report".into()).spawn(move || write_report(kind, &body))
}

fn header(kind: &str, secs: u64, process: &str) -> String {
    format!(
        "cozzle {kind} report\ntime: {}\nversion: {}\nos: {} {}\nprocess: {process}\n",
        utc(secs),
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

/// Time first, so names sort oldest to newest.
fn file_name(secs: u64, pid: u32, process: &str, kind: &str) -> String {
    let stamp: String = utc(secs).chars().filter(char::is_ascii_digit).collect();
    format!("{PREFIX}{stamp}-{pid}-{process}-{kind}.txt")
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// UTC time as `2026-12-07 09:15:02Z`.
fn utc(secs: u64) -> String {
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn reports(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with(PREFIX) && n.ends_with(".txt"))
        .collect();
    names.sort();
    names
}

/// Reports newer than the one last seen, oldest first.
fn new_since<'a>(names: &'a [String], seen: Option<&str>) -> &'a [String] {
    let from = seen.map_or(0, |seen| names.partition_point(|n| n.as_str() <= seen));
    &names[from..]
}

/// Names past the newest `keep`.
fn excess(names: &[String], keep: usize) -> &[String] {
    &names[..names.len().saturating_sub(keep)]
}

fn remove_old_input_logs(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let is_old = || entry.metadata().ok()?.modified().ok()?.elapsed().ok().map(|age| age > INPUT_LOG_FOR);
        if entry.file_name().to_str().is_some_and(|n| n.starts_with(INPUT_LOG) && n.ends_with(".txt")) && is_old() == Some(true) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// At app launch: removes old reports and input records and returns (count, newest) of reports written since the
/// last launch, marking them seen.
pub fn take_new() -> Option<(usize, PathBuf)> {
    let dir = dir()?;
    remove_old_input_logs(&dir);
    let names = reports(&dir);
    for old in excess(&names, KEEP) {
        let _ = std::fs::remove_file(dir.join(old));
    }
    let names = &names[names.len().saturating_sub(KEEP)..];
    let seen = std::fs::read_to_string(dir.join(SEEN)).ok();
    let fresh = new_since(names, seen.as_deref().map(str::trim));
    let newest = fresh.last()?;
    let _ = std::fs::write(dir.join(SEEN), newest);
    Some((fresh.len(), dir.join(newest)))
}

/// Milliseconds since `START` at the UI thread's last tick; 0 until the first one.
static TICK: AtomicU64 = AtomicU64::new(0);
static START: OnceLock<Instant> = OnceLock::new();

fn since_start() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// Called from a frequent UI-thread timer. The first call starts the hang watchdog.
pub fn tick() {
    if TICK.swap(since_start(), Ordering::Relaxed) == 0 {
        let _ = std::thread::Builder::new()
            .name("cozzle-hang-watch".into())
            .spawn(watch_hangs);
    }
}

fn watch_hangs() {
    let step = Duration::from_secs(1);
    // The open hang: its report and when the UI thread last ticked.
    let mut open: Option<(PathBuf, u64)> = None;
    let mut last = since_start();
    loop {
        std::thread::sleep(step);
        let now = since_start();
        // This thread slept far longer than asked: the machine was suspended, not the UI thread.
        let suspended = now - last > 3 * step.as_millis() as u64;
        last = now;
        let tick = TICK.load(Ordering::Relaxed);
        let stalled = Duration::from_millis(now.saturating_sub(tick));
        match &open {
            None if !suspended && stalled >= HANG_AFTER => {
                let body = format!(
                    "The UI thread has not responded for {} s.\n",
                    stalled.as_secs()
                );
                open = write_report("hang", &body).map(|p| (p, tick));
            }
            Some((path, at)) if tick != *at => {
                // Recovered: record how long it lasted, once.
                let lasted = Duration::from_millis(tick.saturating_sub(*at));
                if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(path) {
                    let _ = writeln!(f, "Recovered after about {} s.", lasted.as_secs());
                }
                open = None;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn names_sort_by_time_and_format_utc() {
        assert_eq!(utc(0), "1970-01-01 00:00:00Z");
        assert_eq!(utc(1_796_646_902), "2026-12-07 12:35:02Z");
        let a = file_name(1_796_646_902, 42, "pty-host", "panic");
        assert_eq!(a, "cozzle-20261207123502-42-pty-host-panic.txt");
        assert!(file_name(1_796_646_901, 99, "app", "hang") < a);
        let h = header("hang", 0, "app");
        assert!(h.starts_with("cozzle hang report\ntime: 1970-01-01 00:00:00Z\nversion: "));
    }

    #[test]
    fn new_since_last_seen_and_rotation() {
        let list = names(&["cozzle-1-a", "cozzle-2-a", "cozzle-3-a"]);
        assert_eq!(new_since(&list, None), &list[..]);
        assert_eq!(new_since(&list, Some("cozzle-2-a")), &list[2..]);
        assert!(new_since(&list, Some("cozzle-3-a")).is_empty());
        // The seen report was rotated away: everything newer still counts.
        assert_eq!(new_since(&list, Some("cozzle-0-z")), &list[..]);
        assert_eq!(excess(&list, 2), &list[..1]);
        assert!(excess(&list, 20).is_empty());
    }

    #[test]
    fn take_new_marks_seen_and_prunes() {
        let dir = std::env::temp_dir().join(format!("cozzle-crash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let _ = DIR.set(Some(dir.clone()));
        let Some(Some(used)) = DIR.get() else { unreachable!() };
        assert_eq!(used, &dir, "DIR was set elsewhere first");
        for i in 0..KEEP + 2 {
            std::fs::write(dir.join(format!("{PREFIX}{i:04}-1-app-panic.txt")), "x").unwrap();
        }
        let record = |tab: u32, age: Duration| {
            let path = dir.join(format!("input-tab-{tab}.txt"));
            let file = std::fs::File::create(&path).unwrap();
            file.set_modified(SystemTime::now() - age).unwrap();
            path
        };
        let (old, fresh) = (record(1, Duration::from_secs(2 * 86_400)), record(2, Duration::ZERO));
        let (count, newest) = take_new().unwrap();
        assert!(!old.exists() && fresh.exists(), "a new input record may still be wanted for a bug report");
        assert_eq!(count, KEEP);
        assert!(newest.ends_with(format!("{PREFIX}{:04}-1-app-panic.txt", KEEP + 1)));
        assert_eq!(reports(&dir).len(), KEEP);
        assert!(take_new().is_none());
        let written = write_report("hang", "body\n").unwrap();
        assert!(std::fs::read_to_string(&written).unwrap().ends_with("process: app\nbody\n"));
        assert_eq!(take_new().unwrap().0, 1);
        #[cfg(target_os = "macos")]
        {
            let writer = write_report_in_background("hang", "from the UI thread\n".into()).unwrap();
            let written = writer.join().unwrap().unwrap();
            assert!(std::fs::read_to_string(written).unwrap().ends_with("process: app\nfrom the UI thread\n"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
