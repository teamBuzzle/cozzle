//! Decides when the Git panels read the status again. On macOS the system says which folders changed, so Git runs only
//! then. Elsewhere, and on network drives, a timer does it.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How often the panels look whether a read is due.
pub const TICK: Duration = Duration::from_secs(3);
/// A read without a reported change, in case the system missed one.
const FALLBACK: Duration = Duration::from_secs(60);
/// Time to rest per time a read took, so that slow repositories use at most about 5% of the time.
const REST: u32 = 20;

/// How long to leave Git alone after a read that took `took`.
pub fn rest(took: Duration) -> Duration {
    (took * REST).clamp(TICK, FALLBACK)
}

/// When one panel of one workspace was read last. `K` names both.
pub struct Poll<K> {
    read: Option<(K, Instant)>,
    took: Duration,
    is_changed: bool,
    watch: Option<Watch>,
}

impl<K> Default for Poll<K> {
    fn default() -> Self {
        Self { read: None, took: Duration::ZERO, is_changed: false, watch: None }
    }
}

impl<K: PartialEq> Poll<K> {
    /// Whether to read `shown` now. None while no Git panel can be seen: the first look after that reads at once.
    pub fn is_due(&mut self, shown: Option<K>, now: Instant) -> bool {
        let Some(shown) = shown else {
            self.read = None;
            return false;
        };
        let wait = match &self.read {
            Some((read, _)) if *read != shown => Duration::ZERO,
            None => Duration::ZERO,
            Some(_) if self.watch.is_some() && !self.is_changed => FALLBACK,
            // The timer is never exact, and a read must not wait a whole tick more for that.
            Some(_) => rest(self.took).saturating_sub(TICK / 2),
        };
        let is_due = self.read.as_ref().is_none_or(|(_, at)| now.duration_since(*at) >= wait);
        if is_due {
            self.read = Some((shown, now));
            self.is_changed = false;
        }
        is_due
    }

    /// Something changed, or a read was asked for while another one ran.
    pub fn changed(&mut self) {
        self.is_changed = true;
    }

    /// A read ended.
    pub fn done(&mut self, took: Duration) {
        self.took = took;
    }

    /// Watches `dirs` from now on. `on_change` gets the folders that changed, on a thread of the system.
    pub fn follow(&mut self, dirs: Vec<PathBuf>, on_change: impl Fn(Vec<PathBuf>) + Send + 'static) {
        if self.watch.as_ref().is_none_or(|watch| watch.dirs != dirs) {
            self.watch = Watch::new(dirs, on_change);
            // What changed before the watch started was not reported.
            self.is_changed = true;
        }
    }
}

/// Whether any part of the window can be seen. Only macOS says so; elsewhere it counts as seen.
pub fn is_in_view(window: &gpui_kit::Window) -> bool {
    #[cfg(target_os = "macos")]
    return crate::browser::app_view(window)
        .and_then(|view| view.window())
        .is_none_or(|window| window.occlusionState().contains(objc2_app_kit::NSWindowOcclusionState::Visible));
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        true
    }
}

/// Whether a change in `dir` can change the Git status. Reading the status, fetching objects and writing logs do not.
pub fn matters(dir: &Path) -> bool {
    let mut parts = dir.components().map(|part| part.as_os_str());
    if !parts.any(|part| part == ".git") {
        return true;
    }
    !parts.any(|part| part == "objects" || part == "logs" || part == "lfs")
}

/// Reports changes below `dirs` until it is dropped.
struct Watch {
    dirs: Vec<PathBuf>,
    #[cfg(target_os = "macos")]
    _stream: mac::Stream,
}

impl Watch {
    #[cfg(target_os = "macos")]
    fn new(dirs: Vec<PathBuf>, on_change: impl Fn(Vec<PathBuf>) + Send + 'static) -> Option<Self> {
        if dirs.is_empty() || !dirs.iter().all(|dir| mac::is_local(dir)) {
            return None;
        }
        let stream = mac::Stream::new(&dirs, Box::new(on_change))?;
        Some(Self { dirs, _stream: stream })
    }

    // ponytail: only macOS watches folders. `notify` would do it elsewhere, but as a dependency of its own.
    #[cfg(not(target_os = "macos"))]
    fn new(_: Vec<PathBuf>, _: impl Fn(Vec<PathBuf>) + Send + 'static) -> Option<Self> {
        None
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{CStr, CString, OsStr, c_char, c_void};
    use std::os::unix::ffi::OsStrExt as _;
    use std::path::{Path, PathBuf};

    use objc2_foundation::{NSArray, NSString};

    type OnChange = Box<dyn Fn(Vec<PathBuf>) + Send>;

    /// Seconds in which the system collects changes into one report.
    const LATENCY: f64 = 0.5;
    const SINCE_NOW: u64 = u64::MAX;

    #[repr(C)]
    struct Context {
        version: isize,
        info: *mut c_void,
        retain: *const c_void,
        release: Option<extern "C" fn(*const c_void)>,
        describe: *const c_void,
    }

    type Callback = extern "C" fn(*const c_void, *mut c_void, usize, *const *const c_char, *const u32, *const u64);

    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn FSEventStreamCreate(
            allocator: *const c_void,
            callback: Callback,
            context: *const Context,
            paths: *const c_void,
            since: u64,
            latency: f64,
            flags: u32,
        ) -> *mut c_void;
        fn FSEventStreamSetDispatchQueue(stream: *mut c_void, queue: *mut c_void);
        fn FSEventStreamStart(stream: *mut c_void) -> u8;
        fn FSEventStreamStop(stream: *mut c_void);
        fn FSEventStreamInvalidate(stream: *mut c_void);
        fn FSEventStreamRelease(stream: *mut c_void);
    }
    unsafe extern "C" {
        fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> *mut c_void;
        fn dispatch_release(queue: *mut c_void);
    }

    pub struct Stream(*mut c_void);

    impl Stream {
        pub fn new(dirs: &[PathBuf], on_change: OnChange) -> Option<Self> {
            let paths: Vec<_> = dirs.iter().map(|dir| NSString::from_str(&dir.to_string_lossy())).collect();
            let paths = NSArray::from_retained_slice(&paths);
            let info = Box::into_raw(Box::new(on_change)).cast::<c_void>();
            let context =
                Context { version: 0, info, retain: std::ptr::null(), release: Some(free), describe: std::ptr::null() };
            // SAFETY: an NSArray of NSStrings is a CFArray of CFStrings, and the stream copies it and the context. The
            // stream owns `info` and gives it to `free` when it is gone, after the last callback. It keeps the queue.
            unsafe {
                let stream = FSEventStreamCreate(
                    std::ptr::null(),
                    report,
                    &context,
                    (&raw const *paths).cast(),
                    SINCE_NOW,
                    LATENCY,
                    0,
                );
                if stream.is_null() {
                    free(info);
                    return None;
                }
                let queue = dispatch_queue_create(c"cozzle.git-watch".as_ptr(), std::ptr::null());
                FSEventStreamSetDispatchQueue(stream, queue);
                dispatch_release(queue);
                if FSEventStreamStart(stream) == 0 {
                    FSEventStreamInvalidate(stream);
                    FSEventStreamRelease(stream);
                    return None;
                }
                Some(Self(stream))
            }
        }
    }

    impl Drop for Stream {
        fn drop(&mut self) {
            // SAFETY: created and started in `new`, and stopped only here.
            unsafe {
                FSEventStreamStop(self.0);
                FSEventStreamInvalidate(self.0);
                FSEventStreamRelease(self.0);
            }
        }
    }

    extern "C" fn free(info: *const c_void) {
        // SAFETY: the box from `Stream::new`, which the stream frees once.
        drop(unsafe { Box::from_raw(info.cast_mut().cast::<OnChange>()) });
    }

    extern "C" fn report(
        _: *const c_void,
        info: *mut c_void,
        count: usize,
        paths: *const *const c_char,
        _: *const u32,
        _: *const u64,
    ) {
        // SAFETY: `info` lives as long as the stream, and `paths` holds `count` C strings during this call.
        let (on_change, paths) =
            unsafe { (&*info.cast::<OnChange>(), std::slice::from_raw_parts(paths, count)) };
        let dirs = paths
            .iter()
            // SAFETY: as above.
            .map(|path| PathBuf::from(OsStr::from_bytes(unsafe { CStr::from_ptr(*path) }.to_bytes())))
            .collect();
        on_change(dirs);
    }

    /// The system reports no changes other computers make on a network drive.
    pub fn is_local(dir: &Path) -> bool {
        let Ok(dir) = CString::new(dir.as_os_str().as_bytes()) else { return false };
        // SAFETY: a C string and a struct that `statfs` fills.
        let mut info: libc::statfs = unsafe { std::mem::zeroed() };
        unsafe { libc::statfs(dir.as_ptr(), &mut info) == 0 && info.f_flags & libc::MNT_LOCAL as u32 != 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watched() -> Poll<u8> {
        let watch = Watch {
            dirs: Vec::new(),
            #[cfg(target_os = "macos")]
            _stream: mac::Stream::new(&[std::env::temp_dir()], Box::new(|_| {})).expect("watches"),
        };
        Poll { watch: Some(watch), ..Poll::default() }
    }

    #[test]
    fn reads_only_after_a_change_and_rarely_without_one() {
        let (mut poll, start) = (watched(), Instant::now());
        let at = |secs| start + Duration::from_secs(secs);
        assert!(poll.is_due(Some(1), start));
        assert!(!(1..20).any(|tick| poll.is_due(Some(1), at(tick * 3))), "nothing changed");
        poll.changed();
        assert!(poll.is_due(Some(1), at(58)));
        assert!(!poll.is_due(Some(1), at(61)), "one change, one read");
        assert!(poll.is_due(Some(1), at(118)), "the fallback");
    }

    #[test]
    fn reads_at_once_what_comes_into_view_and_nothing_out_of_view() {
        let (mut poll, now) = (watched(), Instant::now());
        assert!(poll.is_due(Some(1), now));
        assert!(poll.is_due(Some(2), now), "another panel or workspace");
        poll.changed();
        assert!(!poll.is_due(None, now + FALLBACK));
        assert!(poll.is_due(Some(2), now + FALLBACK));
    }

    #[test]
    fn a_slow_read_makes_the_next_one_wait() {
        let (mut poll, start) = (Poll::default(), Instant::now());
        assert!(poll.is_due(Some(1), start));
        poll.done(Duration::from_millis(50));
        assert!(poll.is_due(Some(1), start + TICK), "a timer without a watch");
        poll.done(Duration::from_secs(1));
        poll.changed();
        assert!(!poll.is_due(Some(1), start + TICK * 5));
        assert!(poll.is_due(Some(1), start + TICK * 8));
        assert_eq!(rest(Duration::from_secs(30)), FALLBACK);
    }

    #[test]
    fn git_writing_objects_does_not_matter() {
        assert!(matters(Path::new("/r/src")) && matters(Path::new("/r/.git")) && matters(Path::new("/r/.git/refs/heads")));
        assert!(matters(Path::new("/r/objects")));
        assert!(!matters(Path::new("/r/.git/objects/ab")) && !matters(Path::new("/r/.git/logs/refs")));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_new_file_is_reported() {
        let dir = std::env::temp_dir().join(format!("cozzle-git-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("creates");
        let dir = dunce::canonicalize(&dir).expect("exists");
        let (tx, rx) = std::sync::mpsc::channel();
        let mut poll = Poll::<u8>::default();
        poll.follow(vec![dir.clone()], move |dirs| drop(tx.send(dirs)));
        std::fs::write(dir.join("a.txt"), "x").expect("writes");
        let dirs = rx.recv_timeout(Duration::from_secs(60)).expect("reported");
        assert!(dirs.iter().any(|changed| changed.starts_with(&dir)), "{dirs:?}");
        drop(poll);
        std::fs::remove_dir_all(&dir).expect("removes");
    }
}
