//! Decides when the Git panels read the status again. The system says what changed, so Git runs only then. Where it
//! cannot say, as on network drives, a slow timer does it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How often the panels look whether a read is due.
pub const TICK: Duration = Duration::from_secs(3);
/// A read without a reported change, in case the system missed one.
const FALLBACK: Duration = Duration::from_secs(60);
/// The same where the system reports nothing: a network drive, or more folders than it can watch. Rare, because each
/// read there is slow. Coming back to the window and cozzle's own changes read at once, so only a change by another
/// program waits this long.
const UNWATCHED: Duration = Duration::from_secs(30);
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
            Some(_) if !self.is_changed => {
                let is_watched = self.watch.as_ref().is_some_and(|watch| watch.is_live.load(Ordering::Relaxed));
                if is_watched { FALLBACK } else { UNWATCHED.max(rest(self.took)) }
            }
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

    /// Watches `dirs` from now on. `on_change` gets the files or folders that changed, on another thread.
    pub fn follow(&mut self, dirs: Vec<PathBuf>, on_change: impl Fn(Vec<PathBuf>) + Send + 'static) {
        if self.watch.as_ref().is_none_or(|watch| watch.dirs != dirs) {
            self.watch = Watch::new(dirs, on_change);
            // What changed before the watch started was not reported.
            self.is_changed = true;
        }
    }
}

/// Whether a change at `path` can change the Git status. Reading the status, fetching objects and writing logs do not.
pub fn matters(path: &Path) -> bool {
    let mut parts = path.components().map(|part| part.as_os_str());
    if !parts.any(|part| part == ".git") {
        return true;
    }
    !parts.any(|part| part == "objects" || part == "logs" || part == "lfs")
}

/// Reports changes below `dirs` until it is dropped.
struct Watch {
    dirs: Vec<PathBuf>,
    /// Whether every change is reported. Not yet while the folders are looked up, and not when they are too many.
    is_live: Arc<AtomicBool>,
    #[cfg(target_os = "macos")]
    _stream: mac::Stream,
    #[cfg(not(target_os = "macos"))]
    _stream: folders::Stream,
}

impl Watch {
    #[cfg(target_os = "macos")]
    fn new(dirs: Vec<PathBuf>, on_change: impl Fn(Vec<PathBuf>) + Send + 'static) -> Option<Self> {
        if dirs.is_empty() || !dirs.iter().all(|dir| mac::is_local(dir)) {
            return None;
        }
        let stream = mac::Stream::new(&dirs, Box::new(on_change))?;
        Some(Self { dirs, is_live: Arc::new(AtomicBool::new(true)), _stream: stream })
    }

    #[cfg(not(target_os = "macos"))]
    fn new(dirs: Vec<PathBuf>, on_change: impl Fn(Vec<PathBuf>) + Send + 'static) -> Option<Self> {
        // The system reports no changes other computers make on a network drive.
        if dirs.is_empty() || !dirs.iter().all(|dir| crate::app::image_path::is_on_local_disk(dir)) {
            return None;
        }
        let is_live = Arc::new(AtomicBool::new(false));
        let stream = folders::Stream::new(dirs.clone(), is_live.clone(), on_change);
        Some(Self { dirs, is_live, _stream: stream })
    }
}

/// Windows watches a folder with all that is in it. Linux watches single folders, of which a user has a limited
/// number, so those Git ignores are left out. The tests run the Linux way on macOS too.
#[cfg(any(not(target_os = "macos"), test))]
mod folders {
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
    use std::time::{Duration, Instant};

    use notify::{Error, ErrorKind, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

    /// Changes within this time make one report.
    const LATENCY: Duration = Duration::from_millis(500);
    /// Older systems give a user 8192 watches for all programs, newer ones many more.
    pub const MAX_FOLDERS: usize = 10_000;

    enum Message {
        Event(notify::Result<Event>),
        Stop,
    }

    pub struct Stream(Sender<Message>);

    impl Stream {
        /// Looks up the folders on its own thread, and sets `is_live` while all of them are watched.
        pub fn new(
            dirs: Vec<PathBuf>,
            is_live: Arc<AtomicBool>,
            on_change: impl Fn(Vec<PathBuf>) + Send + 'static,
        ) -> Self {
            let (tx, rx) = channel();
            let events = tx.clone();
            std::thread::spawn(move || {
                // The watcher and all its watches go when this ends, also when there are too many folders.
                if let Err(error) = follow(&dirs, events, &rx, &is_live, on_change) {
                    eprintln!("cozzle: the Git panels read on a timer: {error}");
                }
                is_live.store(false, Ordering::Relaxed);
            });
            Self(tx)
        }
    }

    impl Drop for Stream {
        fn drop(&mut self) {
            // The thread may have ended on its own.
            let _ = self.0.send(Message::Stop);
        }
    }

    fn follow(
        dirs: &[PathBuf],
        events: Sender<Message>,
        rx: &Receiver<Message>,
        is_live: &AtomicBool,
        on_change: impl Fn(Vec<PathBuf>),
    ) -> notify::Result<()> {
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            // Git reading the status opens files too.
            if !matches!(&event, Ok(Event { kind: EventKind::Access(_), .. })) {
                let _ = events.send(Message::Event(event));
            }
        })?;
        let mut watched = HashSet::new();
        let mut looked = Instant::now();
        watch(&mut watcher, &mut watched, dirs)?;
        let mut rest = super::rest(looked.elapsed());
        is_live.store(true, Ordering::Relaxed);
        // What changed before the watch started was not reported.
        on_change(dirs.to_vec());
        // Whether folders may have to be watched that are not, or the other way round.
        let mut is_outdated = false;
        loop {
            let mut events = Vec::new();
            let mut until = is_outdated.then_some(looked + rest);
            while until.is_none_or(|until| events.is_empty() || Instant::now() < until) {
                let wait = until.map_or(Duration::MAX, |until| until.saturating_duration_since(Instant::now()));
                match rx.recv_timeout(wait) {
                    Ok(Message::Event(event)) => {
                        if events.is_empty() {
                            until = Some(Instant::now() + LATENCY);
                        }
                        events.push(event);
                    }
                    Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
                    Err(RecvTimeoutError::Timeout) => break,
                }
            }
            let is_incomplete = events.iter().any(|event| event.as_ref().map_or(true, Event::need_rescan));
            let mut changed: Vec<PathBuf> = events.into_iter().flatten().flat_map(|event| event.paths).collect();
            // A folder that went away or came back is watched no more, nor is what is in it.
            let gone: Vec<PathBuf> =
                changed.iter().filter(|path| watched.contains(*path) && !dirs.contains(path)).cloned().collect();
            if !gone.is_empty() {
                watched.retain(|dir| !gone.iter().any(|gone| dir.starts_with(gone)));
            }
            is_outdated |= is_incomplete
                || changed.iter().any(|path| {
                    let has_rules = path.ends_with(".gitignore") || path.ends_with("info/exclude");
                    has_rules || !watched.contains(path) && path.is_dir()
                });
            is_outdated &= !cfg!(windows);
            let mut has_missed = is_incomplete;
            if is_outdated && looked.elapsed() >= rest {
                looked = Instant::now();
                // Files made in a new folder before it was watched were not reported.
                has_missed |= watch(&mut watcher, &mut watched, dirs)?;
                rest = super::rest(looked.elapsed());
                is_outdated = false;
            }
            if has_missed {
                changed.extend(dirs.iter().cloned());
            }
            if !changed.is_empty() {
                on_change(changed);
            }
        }
    }

    /// Makes `watched` the folders below `dirs` that matter now. Returns whether there are new ones.
    fn watch(
        watcher: &mut RecommendedWatcher,
        watched: &mut HashSet<PathBuf>,
        dirs: &[PathBuf],
    ) -> notify::Result<bool> {
        if cfg!(windows) {
            for dir in dirs {
                watcher.watch(dir, RecursiveMode::Recursive)?;
            }
            return Ok(true);
        }
        let wanted = list(dirs, MAX_FOLDERS).ok_or_else(|| Error::new(ErrorKind::MaxFilesWatch))?;
        for dir in watched.difference(&wanted) {
            let _ = watcher.unwatch(dir);
        }
        watched.retain(|dir| wanted.contains(dir));
        let mut has_new = false;
        for dir in wanted {
            if watched.contains(&dir) {
                continue;
            }
            match watcher.watch(&dir, RecursiveMode::NonRecursive) {
                Ok(()) => has_new |= watched.insert(dir),
                Err(error) if matches!(error.kind, ErrorKind::MaxFilesWatch) => return Err(error),
                // Gone since it was listed, or not readable, which Git cannot read either.
                Err(_) => {}
            }
        }
        Ok(has_new)
    }

    /// The first of `dirs` with the folders in it that Git does not ignore, and what matters in the Git folders found
    /// there and in the other `dirs`, which are Git folders themselves. None when there are more than `max`.
    pub fn list(dirs: &[PathBuf], max: usize) -> Option<HashSet<PathBuf>> {
        let mut found = HashSet::new();
        let (root, git_dirs) = dirs.split_first()?;
        let mut files = ignore::WalkBuilder::new(root);
        files.hidden(false).ignore(false).filter_entry(|entry| entry.file_name() != ".git");
        add(&files, &mut found, max)?;
        let inside: Vec<PathBuf> = found.iter().map(|dir| dir.join(".git")).filter(|dir| dir.is_dir()).collect();
        for dir in inside.iter().chain(git_dirs) {
            let mut files = ignore::WalkBuilder::new(dir);
            files.standard_filters(false).filter_entry(|entry| !is_noise(entry.path()));
            add(&files, &mut found, max)?;
        }
        Some(found)
    }

    fn is_noise(path: &Path) -> bool {
        path.file_name().is_some_and(|name| name == "objects" || name == "logs" || name == "lfs")
    }

    fn add(files: &ignore::WalkBuilder, found: &mut HashSet<PathBuf>, max: usize) -> Option<()> {
        for entry in files.build().flatten() {
            if entry.file_type().is_some_and(|kind| kind.is_dir()) {
                found.insert(entry.into_path());
            }
            if found.len() > max {
                return None;
            }
        }
        Some(())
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
        let dirs = vec![dunce::canonicalize(std::env::temp_dir()).expect("exists")];
        let is_live = Arc::new(AtomicBool::new(true));
        let watch = Watch {
            #[cfg(target_os = "macos")]
            _stream: mac::Stream::new(&dirs, Box::new(|_| {})).expect("watches"),
            #[cfg(not(target_os = "macos"))]
            _stream: folders::Stream::new(Vec::new(), Arc::default(), |_| {}),
            dirs,
            is_live,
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
        poll.changed();
        assert!(poll.is_due(Some(1), start + TICK));
        poll.done(Duration::from_secs(1));
        poll.changed();
        assert!(!poll.is_due(Some(1), start + TICK * 5));
        assert!(poll.is_due(Some(1), start + TICK * 8));
        assert_eq!(rest(Duration::from_secs(30)), FALLBACK);
    }

    #[test]
    fn a_slow_timer_reads_what_the_system_does_not_watch() {
        let start = Instant::now();
        let too_many = watched();
        too_many.watch.as_ref().expect("watches").is_live.store(false, Ordering::Relaxed);
        for mut poll in [Poll::default(), too_many] {
            assert!(poll.is_due(Some(1), start));
            assert!(!poll.is_due(Some(1), start + UNWATCHED - TICK));
            assert!(poll.is_due(Some(1), start + UNWATCHED));
        }
    }

    #[test]
    fn git_writing_objects_does_not_matter() {
        assert!(matters(Path::new("/r/src")) && matters(Path::new("/r/.git")) && matters(Path::new("/r/.git/refs/heads")));
        assert!(matters(Path::new("/r/objects")));
        assert!(!matters(Path::new("/r/.git/objects/ab")) && !matters(Path::new("/r/.git/logs/refs")));
    }

    /// A repository with an ignored folder, for the tests that need one on disk.
    fn repository(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cozzle-git-watch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for sub in ["src/deep", "node_modules/a/b", ".git/objects/ab", ".git/logs/refs", ".git/refs/heads", ".git/info"] {
            std::fs::create_dir_all(dir.join(sub)).expect("creates");
        }
        std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").expect("writes");
        std::fs::write(dir.join(".gitignore"), "node_modules/\nlater/\n").expect("writes");
        dunce::canonicalize(&dir).expect("exists")
    }

    /// Waits for a report that holds `path`, for a watch that reports what it finds on the way too.
    fn wait_for(rx: &std::sync::mpsc::Receiver<Vec<PathBuf>>, path: &Path) {
        while !rx.recv_timeout(Duration::from_secs(60)).expect("reported").iter().any(|p| path.starts_with(p)) {}
    }

    #[test]
    fn a_new_file_is_reported() {
        let dir = repository("poll");
        let (tx, rx) = std::sync::mpsc::channel();
        let mut poll = Poll::<u8>::default();
        poll.follow(vec![dir.clone()], move |dirs| drop(tx.send(dirs)));
        // Elsewhere than on macOS the first report says that the watch has begun.
        if !cfg!(target_os = "macos") {
            wait_for(&rx, &dir);
        }
        std::fs::write(dir.join("a.txt"), "x").expect("writes");
        wait_for(&rx, &dir.join("a.txt"));
        assert!(poll.watch.as_ref().is_some_and(|watch| watch.is_live.load(Ordering::Relaxed)));
        drop(poll);
        std::fs::remove_dir_all(&dir).expect("removes");
    }

    #[test]
    fn ignored_folders_are_not_watched() {
        let dir = repository("list");
        let other = repository("list-other");
        let dirs = [dir.clone(), other.join(".git")];
        let found = folders::list(&dirs, folders::MAX_FOLDERS).expect("few");
        for sub in ["", "src", "src/deep", ".git", ".git/refs/heads", ".git/info"] {
            assert!(found.contains(&dir.join(sub)), "{sub}");
        }
        for sub in ["node_modules", "node_modules/a", ".git/objects", ".git/objects/ab", ".git/logs"] {
            assert!(!found.contains(&dir.join(sub)), "{sub}");
        }
        assert!(found.contains(&other.join(".git/refs/heads")) && !found.contains(&other.join("src")));
        assert!(!found.contains(&other.join(".git/objects")));
        assert!(folders::list(&dirs, 3).is_none(), "too many");
        // A worktree in a folder that the repository around it ignores.
        let worktree = dir.join("later/worktree");
        std::fs::create_dir_all(worktree.join("src")).expect("creates");
        std::fs::write(worktree.join(".git"), "gitdir: ../../.git/worktrees/worktree\n").expect("writes");
        let found = folders::list(&[worktree.clone(), dir.join(".git")], folders::MAX_FOLDERS).expect("few");
        assert!(found.contains(&worktree.join("src")) && found.contains(&dir.join(".git/refs/heads")));
        for dir in [dir, other] {
            std::fs::remove_dir_all(&dir).expect("removes");
        }
    }

    #[test]
    fn new_folders_are_watched_and_commits_noticed() {
        let dir = repository("folders");
        let (tx, rx) = std::sync::mpsc::channel();
        let is_live = Arc::new(AtomicBool::new(false));
        let stream = folders::Stream::new(vec![dir.clone()], is_live.clone(), move |paths| drop(tx.send(paths)));
        // The start reports the folder itself. What follows must name the file, as a watched parent does.
        wait_for(&rx, &dir);
        assert!(is_live.load(Ordering::Relaxed));
        let wait_for_file = |path: PathBuf| {
            std::fs::write(&path, "x").expect("writes");
            while !rx.recv_timeout(Duration::from_secs(60)).expect("reported").contains(&path) {}
        };
        std::fs::create_dir_all(dir.join("new/inner")).expect("creates");
        // The folder itself is reported again once the new ones are watched. Windows watches them from the start.
        while !cfg!(windows) && !rx.recv_timeout(Duration::from_secs(60)).expect("reported").contains(&dir) {}
        wait_for_file(dir.join("new/inner/a.txt"));
        for file in [".git/index", ".git/HEAD", ".git/refs/heads/main"] {
            wait_for_file(dir.join(file));
        }
        drop(stream);
        while rx.recv_timeout(Duration::from_secs(60)).is_ok() {}
        // The thread says so right after it let go of the channel.
        let start = Instant::now();
        while is_live.load(Ordering::Relaxed) {
            assert!(start.elapsed() < Duration::from_secs(60), "nothing watches any more");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::fs::remove_dir_all(&dir).expect("removes");
    }
}
