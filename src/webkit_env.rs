//! Safe rendering for the Linux web view (WebKitGTK).
//!
//! WebKitGTK's DMA-BUF renderer shows blank pages or crashes the web process with some GPU drivers,
//! most often the NVIDIA proprietary driver on Wayland. `WEBKIT_DISABLE_DMABUF_RENDERER=1` avoids it.
//! After a launch that died while making a web view, cozzle also sets
//! `WEBKIT_DISABLE_COMPOSITING_MODE=1`, the older and slower fallback for drivers where the first
//! one is not enough. Both are read when WebKitGTK starts, so they are set in `main` before any thread.
//! A value the user already put in the environment is never changed.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// The settings key and its values: `auto` decides from the system, `on` always, `off` never.
pub const KEY: &str = "browserSafeRendering";

const DMABUF: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
const COMPOSITING: &str = "WEBKIT_DISABLE_COMPOSITING_MODE";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reason {
    /// `browserSafeRendering` is `on`.
    Setting,
    /// The NVIDIA proprietary driver on Wayland.
    NvidiaWayland,
    /// An earlier launch died or failed while making a web view.
    Crashed,
}

/// Whether to turn on safe rendering, and why.
pub fn decide(mode: &str, env_set: bool, nvidia: bool, wayland: bool, crashed: bool) -> Option<Reason> {
    match mode {
        _ if env_set => None,
        "off" => None,
        "on" => Some(Reason::Setting),
        _ if crashed => Some(Reason::Crashed),
        _ if nvidia && wayland => Some(Reason::NvidiaWayland),
        _ => None,
    }
}

/// The variables to set for `reason`.
pub fn vars(reason: Reason) -> &'static [&'static str] {
    match reason {
        Reason::Crashed => &[DMABUF, COMPOSITING],
        Reason::Setting | Reason::NvidiaWayland => &[DMABUF],
    }
}

/// Set when this launch runs in safe mode because of an earlier failure: the marker then stays after
/// a good start, so safe mode sticks instead of failing again on every other launch.
static KEEP_MARKER: AtomicBool = AtomicBool::new(false);

fn marker_dir() -> Option<PathBuf> {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(cache.join("cozzle"))
}

const MARKER: &str = "webview-starting";

fn crashed_in(dir: &Path) -> bool {
    dir.join(MARKER).exists()
}

/// Written right before the first web view is made.
fn begin_in(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join(MARKER), b"");
}

/// After the first web view was made. `keep` leaves the marker (safe mode stays on).
fn succeeded_in(dir: &Path, keep: bool) {
    if !keep {
        let _ = std::fs::remove_file(dir.join(MARKER));
    }
}

/// Decides and sets the variables. Call from `main` before any thread starts.
pub fn apply(mode: &str) {
    let env_set = std::env::var_os(DMABUF).is_some() || std::env::var_os(COMPOSITING).is_some();
    let nvidia = Path::new("/proc/driver/nvidia/version").exists();
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    let crashed = marker_dir().is_some_and(|d| crashed_in(&d));
    let reason = decide(mode, env_set, nvidia, wayland, crashed);
    KEEP_MARKER.store(reason == Some(Reason::Crashed), Ordering::Relaxed);
    match reason {
        Some(reason) => {
            for name in vars(reason) {
                // SAFETY: called from `main` before any other thread exists.
                unsafe { std::env::set_var(name, "1") };
            }
            eprintln!("cozzle: browser safe rendering on ({reason:?}): {}", vars(reason).join(", "));
        }
        None if env_set => eprintln!("cozzle: browser rendering left to the WEBKIT_* variables already set"),
        None => eprintln!("cozzle: browser safe rendering off (setting {mode})"),
    }
}

/// Before the first web view of this launch.
pub fn begin() {
    if let Some(dir) = marker_dir() {
        begin_in(&dir);
    }
}

/// After a web view was made.
pub fn succeeded() {
    if let Some(dir) = marker_dir() {
        succeeded_in(&dir, KEEP_MARKER.load(Ordering::Relaxed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_mode_picks_safe_rendering_only_when_needed() {
        // auto: NVIDIA on Wayland, or after a failed start.
        assert_eq!(decide("auto", false, true, true, false), Some(Reason::NvidiaWayland));
        assert_eq!(decide("auto", false, true, false, false), None);
        assert_eq!(decide("auto", false, false, true, false), None);
        assert_eq!(decide("auto", false, false, false, true), Some(Reason::Crashed));
        // on and off win over detection.
        assert_eq!(decide("on", false, false, false, false), Some(Reason::Setting));
        assert_eq!(decide("off", false, true, true, true), None);
        // A value the user set in the environment is never overridden.
        assert_eq!(decide("on", true, true, true, true), None);
        // Only a failed start also turns off compositing.
        assert_eq!(vars(Reason::Crashed), &[DMABUF, COMPOSITING]);
        assert_eq!(vars(Reason::NvidiaWayland), &[DMABUF]);
    }

    #[test]
    fn marker_survives_a_crash_and_clears_after_success() {
        let dir = std::env::temp_dir().join(format!("cozzle-webkit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!crashed_in(&dir));
        begin_in(&dir);
        // The process died here: the next launch sees the marker.
        assert!(crashed_in(&dir));
        // A normal launch clears it after the web view is made.
        succeeded_in(&dir, false);
        assert!(!crashed_in(&dir));
        // A launch in safe mode because of the crash keeps it, so safe mode sticks.
        begin_in(&dir);
        succeeded_in(&dir, true);
        assert!(crashed_in(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
