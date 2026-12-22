//! Removes the clones of the app that the Chromium engine leaves behind.
//!
//! Each time the engine starts, it clones the app bundle to
//! `<user temp>/../X/<bundle id>.code_sign_clone/code_sign_clone.XXXXXX/` and hard-links the running
//! program into the clone. So the running app keeps a valid signature on disk after an update replaced its
//! bundle, which is why the clone is not turned off. The engine deletes it at the end of its own
//! `shutdown()`, which cozzle cannot call (`cef_runtime::shut_down`), and a crash skips that too. macOS
//! empties the folder only when it starts.

use std::collections::HashMap;
use std::ffi::{CStr, CString, OsStr, c_char, c_int, c_void};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The engine makes a clone in several steps, and the running program is linked in last. Until then the
/// clone looks unused, so a new one is left alone: another cozzle may be starting right now.
const MIN_AGE: Duration = Duration::from_secs(60);

/// Deletes the clones earlier runs left, in the background. Call it before the engine starts: the clones
/// are listed at once, so the one this run gets is never among them.
pub fn sweep() {
    let Some((root, id)) = clone_root().zip(bundle_id()) else { return };
    let clones = clones_in(&root, &id);
    if clones.is_empty() {
        return;
    }
    let thread = std::thread::Builder::new().name("chromium-clones".into());
    if let Err(error) = thread.spawn(move || remove_unused(&clones)) {
        eprintln!("cozzle: could not clean up after Chromium: {error}");
    }
}

/// The folder `X` next to the user's temp folder. The system names it, as TMPDIR could lead elsewhere.
fn clone_root() -> Option<PathBuf> {
    let mut temp = [0_u8; libc::PATH_MAX as usize];
    // SAFETY: writes at most the size passed, with a NUL at the end.
    let len = unsafe { libc::confstr(libc::_CS_DARWIN_USER_TEMP_DIR, temp.as_mut_ptr().cast(), temp.len()) };
    if len == 0 || len > temp.len() {
        return None;
    }
    let temp = CStr::from_bytes_until_nul(&temp).ok()?;
    Some(Path::new(OsStr::from_bytes(temp.to_bytes())).parent()?.join("X"))
}

/// None outside an app bundle, where the engine makes no clone.
fn bundle_id() -> Option<String> {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    // SAFETY: a class method and a read-only property; both may give nil.
    unsafe {
        let bundle: Option<Retained<AnyObject>> = msg_send![class!(NSBundle), mainBundle];
        let id: Option<Retained<objc2_foundation::NSString>> = msg_send![&*bundle?, bundleIdentifier];
        Some(id?.to_string())
    }
}

/// The clones of the app `id`: real folders of this user, with names as the engine makes them.
fn clones_in(root: &Path, id: &str) -> Vec<PathBuf> {
    let folder = root.join(format!("{id}.code_sign_clone"));
    if !is_own_folder(&folder) {
        return Vec::new();
    }
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter(|entry| entry.file_name().to_str().is_some_and(is_clone_name))
        .map(|entry| entry.path())
        .filter(|path| is_own_folder(path))
        .collect()
}

/// `code_sign_clone.XXXXXX`, filled in by mkdtemp.
fn is_clone_name(name: &str) -> bool {
    name.strip_prefix("code_sign_clone.")
        .is_some_and(|end| end.len() == 6 && end.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn is_own_folder(path: &Path) -> bool {
    let me = crate::pty_proto::my_uid();
    path.symlink_metadata().is_ok_and(|found| found.is_dir() && found.uid() == me)
}

// ponytail: when cozzle quits in the middle of a deletion, the rest of that one clone has no program any
// more and stays until the Mac restarts; delete the program last if that ever adds up.
fn remove_unused(clones: &[PathBuf]) {
    // Clones of the same cozzle version share the program's file, and each search looks at every process.
    let mut used = HashMap::new();
    for clone in clones {
        let Some(program) = program_in(clone).filter(|_| is_old_enough(clone)) else { continue };
        let Ok(file) = program.symlink_metadata() else { continue };
        let is_used = *used.entry((file.dev(), file.ino())).or_insert_with(|| is_used_by_another(&program));
        if !is_used && let Err(error) = std::fs::remove_dir_all(clone) {
            eprintln!("cozzle: could not delete {}: {error}", clone.display());
        }
    }
}

/// The program in the cloned bundle. A clone without one says nothing about who uses it.
fn program_in(clone: &Path) -> Option<PathBuf> {
    let bundles = std::fs::read_dir(clone).ok()?.flatten();
    bundles
        .map(|bundle| bundle.path().join("Contents/MacOS/cozzle"))
        .find(|program| program.symlink_metadata().is_ok_and(|found| found.is_file()))
}

/// False also for a time in the future, after the clock was set back.
fn is_old_enough(clone: &Path) -> bool {
    let made = clone.symlink_metadata().and_then(|found| found.modified());
    made.is_ok_and(|made| made.elapsed().is_ok_and(|age| age >= MIN_AGE))
}

/// Whether another process runs this file, by any of its hard links. True when the system does not tell.
/// This process does not count: it has no clone yet, but its program is the one in clones of its version.
fn is_used_by_another(program: &Path) -> bool {
    // libproc.h
    const ALL_PIDS: u32 = 1;
    unsafe extern "C" {
        fn proc_listpidspath(
            kind: u32,
            kind_info: u32,
            path: *const c_char,
            flags: u32,
            pids: *mut c_void,
            size: c_int,
        ) -> c_int;
    }
    let Ok(path) = CString::new(program.as_os_str().as_bytes()) else { return true };
    // A process is listed at most twice, so there is room for another one next to this one.
    let mut pids = [0_i32; 4];
    let size = std::mem::size_of_val(&pids) as c_int;
    // SAFETY: a NUL-terminated path, and a buffer as long as the size passed.
    let bytes = unsafe { proc_listpidspath(ALL_PIDS, 0, path.as_ptr(), 0, pids.as_mut_ptr().cast(), size) };
    let Ok(bytes) = usize::try_from(bytes) else { return true };
    let me = std::process::id() as i32;
    pids.iter().take(bytes / std::mem::size_of::<i32>()).any(|pid| *pid != me)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufRead as _;
    use std::process::{Command, Stdio};

    const APP: &str = "test.invalid.clones";
    /// Set in the process that plays the running app; its value is the root of the clones.
    const RUNNING: &str = "COZZLE_TEST_CLONES";
    /// The line it prints once it runs.
    const READY: &str = "ready";

    struct TestFolder(PathBuf);

    impl TestFolder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("cozzle-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TestFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A clone as the engine makes it, two minutes old, with `program` linked in.
    fn clone(root: &Path, id: &str, name: &str, program: &Path) -> PathBuf {
        let clone = root.join(format!("{id}.code_sign_clone")).join(name);
        let folder = clone.join("cozzle.app.bundle/Contents/MacOS");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::hard_link(program, folder.join("cozzle")).unwrap();
        set_age(&clone, MIN_AGE * 2);
        clone
    }

    fn set_age(clone: &Path, age: Duration) {
        std::fs::File::open(clone).unwrap().set_modified(std::time::SystemTime::now() - age).unwrap();
    }

    #[test]
    fn a_clone_goes_only_when_no_other_process_runs_its_program() {
        let sweep = |root: &Path| remove_unused(&clones_in(root, APP));
        if let Some(root) = std::env::var_os(RUNNING) {
            // The running app, until the test closes its input. Then it sweeps as the only one left.
            println!("\n{READY}");
            std::io::copy(&mut std::io::stdin(), &mut std::io::sink()).unwrap();
            sweep(Path::new(&root));
            return;
        }
        let folder = TestFolder::new("cef-clones-used");
        let root = folder.0.join("X");
        // A file of its own: other tests may run from this test program at the same time.
        let (app, old_app) = (folder.0.join("cozzle"), folder.0.join("old"));
        std::fs::copy(std::env::current_exe().unwrap(), &app).unwrap();
        std::fs::write(&old_app, "an earlier version").unwrap();
        let used = clone(&root, APP, "code_sign_clone.aB3dE6", &app);
        let unused = clone(&root, APP, "code_sign_clone.000000", &old_app);
        let name = concat!(module_path!(), "::a_clone_goes_only_when_no_other_process_runs_its_program");
        let mut running = Command::new(&app)
            .args([name.split_once("::").unwrap().1, "--exact", "--nocapture"])
            .env(RUNNING, &root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        // A program that is still starting does not survive the loss of its file.
        let mut output = std::io::BufReader::new(running.stdout.take().unwrap()).lines();
        assert!(output.any(|line| line.unwrap() == READY), "the program did not start");
        // As after an update, when the clone holds the only name of the running program.
        std::fs::remove_file(&app).unwrap();
        sweep(&root);
        assert_eq!((used.exists(), unused.exists()), (true, false));
        drop(running.stdin.take());
        output.for_each(drop);
        assert!(running.wait().unwrap().success());
        assert!(!used.exists(), "its own program does not keep a clone");
    }

    #[test]
    fn everything_else_in_the_folder_stays() {
        let folder = TestFolder::new("cef-clones-other");
        let root = folder.0.join("X");
        let program = folder.0.join("program");
        std::fs::write(&program, "program").unwrap();
        let sweep = |id: &str| remove_unused(&clones_in(&root, id));
        let gone = clone(&root, APP, "code_sign_clone.abcdef", &program);
        let mut kept = vec![
            clone(&root, "test.invalid.clones.other", "code_sign_clone.abcdef", &program),
            clone(&root, "test.invalid", "code_sign_clone.abcdef", &program),
        ];
        for name in ["code_sign_clone.abcde", "code_sign_clone.abcdefg", "code_sign_clone.abc.ef", "mine.abcdef"] {
            kept.push(clone(&root, APP, name, &program));
        }
        // Just made, or made in the future: another cozzle may be starting.
        let new = clone(&root, APP, "code_sign_clone.newnew", &program);
        set_age(&new, Duration::ZERO);
        let future = clone(&root, APP, "code_sign_clone.future", &program);
        std::fs::File::open(&future).unwrap().set_modified(std::time::SystemTime::now() + MIN_AGE * 60).unwrap();
        // Nothing tells who uses it.
        let empty = clone(&root, APP, "code_sign_clone.empty0", &program);
        std::fs::remove_dir_all(empty.join("cozzle.app.bundle")).unwrap();
        set_age(&empty, MIN_AGE * 2);
        // Links, to one clone and to all clones of an app.
        let elsewhere = clone(&folder.0, "elsewhere", "code_sign_clone.abcdef", &program);
        let link = gone.with_file_name("code_sign_clone.linked");
        std::os::unix::fs::symlink(&elsewhere, &link).unwrap();
        let linked_app = root.join("test.invalid.linked.code_sign_clone");
        std::os::unix::fs::symlink(elsewhere.parent().unwrap(), linked_app).unwrap();
        kept.extend([new, future, empty, elsewhere, link]);

        sweep(APP);
        sweep("test.invalid.linked");
        sweep("test.invalid.missing");
        assert!(!gone.exists());
        for path in kept {
            assert!(path.exists(), "{}", path.display());
        }
        assert!(program.exists());
    }

    #[test]
    fn the_clones_are_looked_for_next_to_the_users_temp_folder() {
        let root = clone_root().unwrap();
        assert!(root.starts_with("/var/folders") && root.ends_with("X"), "{}", root.display());
        assert_eq!(bundle_id(), None, "tests never reach the clones of a real app");
    }
}
