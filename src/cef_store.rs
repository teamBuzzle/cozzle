//! Gets the optional Chromium engine, checks it, and puts it into the app bundle or takes it out.
//!
//! The engine is not part of a cozzle download. It comes from the official build server in the one
//! version this cozzle was built for, and two checksums in this file decide about it: the archive's
//! before anything is unpacked, and the whole engine folder's before every load (`prepare`).
//!
//! A checked copy stays in cozzle's data folder. `prepare` clones it into `Contents/Frameworks` when
//! the app starts, because the sandbox of the engine's helpers reads nothing outside the bundle. An
//! update replaces the bundle, and the next start puts the engine back the same way. The engine in the
//! bundle breaks the bundle's resource seal, so it is taken out again when Chromium tabs are off.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
#[cfg(not(test))]
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::i18n::{tr, tr_args};
use crate::cef_runtime::{FRAMEWORK, VERSION, framework_version, frameworks_dir, version_matches};

const HOST: &str = "cef-builds.spotifycdn.com";
/// The archive's name without its ending, which is also the folder inside it.
const ARCHIVE: &str = "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_macosarm64_minimal";
const ARCHIVE_SHA256: &str = "45a375d112040bd5b1aa38df1dedb6152b5bc44fd5cf5ee5fca85a3050aa7647";
/// `tree_digest` of the engine folder in that archive.
const TREE_SHA256: &str = "89c2d9013bab6fdad9bfee7477403dd1c1dac824d389ee9d619ee8ef3d54c72b";
pub const DOWNLOAD_BYTES: u64 = 140_860_980;
/// Disk use once installed. The copy in the bundle is a clone and takes no more space on APFS.
pub const DISK_BYTES: u64 = 361_000_000;
/// When this version was published: 2026-12-03.
const PUBLISHED: u64 = 1_796_256_000;
/// Chromium gets a new main version about every four weeks and security fixes nearly every week, so
/// five weeks without a newer engine means that known holes are open.
const OLD_DAYS: u64 = 35;
/// From here on the engine could have a hole that has been public for 60 days, the longest the project
/// leaves one open, so it is not started any more.
const REFUSED_DAYS: u64 = 60;
const DAY: u64 = 24 * 60 * 60;
const LICENSE: &str = "LICENSE.txt";
const CREDITS: &str = "CREDITS.html";

/// What the one running download is doing, or why the last one failed.
#[derive(Clone, Debug, PartialEq)]
pub enum Work {
    Idle,
    Downloading(u64),
    Checking,
    Failed(String),
    /// Downloaded in this run.
    Done,
}

static WORK: Mutex<Work> = Mutex::new(Work::Idle);

fn set_work(work: Work) {
    *WORK.lock().unwrap_or_else(|e| e.into_inner()) = work;
}

pub fn work() -> Work {
    WORK.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn is_busy() -> bool {
    matches!(work(), Work::Downloading(_) | Work::Checking)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Age {
    Fine,
    /// Still works; the user should update cozzle.
    Old,
    /// Not started any more.
    Refused,
}

pub fn age() -> Age {
    age_at(now())
}

#[cfg(not(test))]
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_secs()
}

/// Days since `PUBLISHED` in tests, which must not start to fail when the engine gets old.
#[cfg(test)]
pub static TEST_DAYS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(test)]
fn now() -> u64 {
    PUBLISHED + TEST_DAYS.load(std::sync::atomic::Ordering::Relaxed) * DAY
}

/// Too old to open pages with. Also asked while the app runs, since it may run for weeks.
pub fn is_refused() -> bool {
    age() == Age::Refused
}

fn age_at(now: u64) -> Age {
    match now.saturating_sub(PUBLISHED) / DAY {
        days if days >= REFUSED_DAYS => Age::Refused,
        days if days >= OLD_DAYS => Age::Old,
        _ => Age::Fine,
    }
}

fn store() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|home| !home.is_empty())?;
    Some(PathBuf::from(home).join("Library/Application Support/cozzle/chromium-engine"))
}

/// Where the checked copy of the version this cozzle needs belongs.
fn stored() -> Option<PathBuf> {
    Some(store()?.join(VERSION))
}

fn has_version(framework: &Path) -> bool {
    framework_version(framework).is_some_and(|found| version_matches(&found))
}

/// Whether the engine this cozzle needs was downloaded.
pub fn is_installed() -> bool {
    stored().is_some_and(|dir| has_version(&dir.join(FRAMEWORK)))
}

/// Whether the user downloaded an engine before, perhaps the one of an older cozzle.
pub fn had_engine() -> bool {
    store().is_some_and(|store| folders(&store).is_ok_and(|folders| !folders.is_empty()))
}

/// The engines in the store. Other files there (the Finder leaves some) do not count.
fn folders(store: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut folders = Vec::new();
    for entry in std::fs::read_dir(store)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            folders.push(entry.path());
        }
    }
    Ok(folders)
}

/// The engine's license notices, once it is downloaded.
pub fn credits() -> Option<PathBuf> {
    stored().map(|dir| dir.join(CREDITS)).filter(|file| file.exists())
}

/// Downloads and checks the engine in the background. `work` tells how far it is.
pub fn install() -> Result<(), String> {
    {
        let mut work = WORK.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(*work, Work::Downloading(_) | Work::Checking) {
            return Ok(());
        }
        *work = Work::Downloading(0);
    }
    let thread = std::thread::Builder::new().name("chromium-engine".into());
    let started = thread.spawn(|| {
        set_work(match download() {
            Ok(()) => Work::Done,
            Err(error) => Work::Failed(error),
        });
    });
    started.map(drop).map_err(|error| {
        set_work(Work::Failed(error.to_string()));
        error.to_string()
    })
}

fn download() -> Result<(), String> {
    if is_installed() {
        return Ok(());
    }
    let store = store().ok_or("no home folder for the Chromium engine")?;
    let archive = crate::update::work_dir()?.join("chromium-engine.tar.bz2");
    // This server wants `+` written as %2B.
    // Tests never reach the real server.
    let host = if cfg!(test) { "engine.invalid" } else { HOST };
    let url = format!("https://{host}/{}.tar.bz2", ARCHIVE.replace('+', "%2B"));
    let progress = |got| set_work(Work::Downloading(got));
    let result = crate::update::fetch_from(&[host], &url, &archive, DOWNLOAD_BYTES, true, &progress)
        .and_then(|code| match code {
            200 => Ok(()),
            code => Err(tr_args("chromium.error.server", &[("code", &code)])),
        })
        .and_then(|()| {
            set_work(Work::Checking);
            unpack(&archive, ARCHIVE_SHA256, TREE_SHA256, &store)
        });
    let _ = std::fs::remove_file(&archive);
    result
}

/// Checks `archive`, unpacks the engine from it and puts it into `store` in one step, so a broken or
/// half-written engine never sits in its final place.
fn unpack(archive: &Path, archive_sha256: &str, tree_sha256: &str, store: &Path) -> Result<(), String> {
    if crate::update::sha256(archive)? != archive_sha256 {
        return Err(tr("chromium.error.checksum").into());
    }
    // Everything in the store is deleted below, so it must not lead to another folder.
    if store.symlink_metadata().is_ok_and(|found| found.is_symlink()) {
        return Err(format!("{} is a link", store.display()));
    }
    crate::cef_runtime::make_private_dir(store)?;
    // What an interrupted run left, and the engines of older cozzle versions.
    for old in folders(store).map_err(text)? {
        std::fs::remove_dir_all(old).map_err(text)?;
    }
    let staging = store.join(".new");
    std::fs::create_dir(&staging).map_err(text)?;
    let result = (|| {
        let mut tar = crate::background::command("/usr/bin/tar");
        tar.arg("-xjf").arg(archive).arg("-C").arg(&staging).args(["--strip-components", "1"]);
        tar.arg(format!("{ARCHIVE}/Release/{FRAMEWORK}"));
        tar.args([LICENSE, CREDITS].map(|name| format!("{ARCHIVE}/{name}")));
        let out = tar.output().map_err(text)?;
        if !out.status.success() {
            let why = String::from_utf8_lossy(&out.stderr);
            return Err(tr_args("chromium.error.unpack", &[("error", &why.trim())]));
        }
        let release = staging.join("Release");
        std::fs::rename(release.join(FRAMEWORK), staging.join(FRAMEWORK)).map_err(text)?;
        std::fs::remove_dir(release).map_err(text)?;
        if tree_digest(&staging.join(FRAMEWORK))? != tree_sha256 {
            return Err(tr("chromium.error.checksum").into());
        }
        std::fs::rename(&staging, store.join(VERSION)).map_err(text)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result
}

fn app_folder(error: impl std::fmt::Display) -> String {
    tr_args("chromium.error.app_folder", &[("error", &error)])
}

fn text(error: std::io::Error) -> String {
    error.to_string()
}

/// One checksum over every file of a folder: the SHA-256 of `<sha256 of the file>  <path>` lines in
/// byte order of the paths, which start with the folder's own name. A link, or anything else that is
/// neither a file nor a folder, is an error, since it could lead out of what was checked. The same as
/// `find <folder> -type f -print0 | LC_ALL=C sort -z | xargs -0 shasum -a 256 | shasum -a 256`.
fn tree_digest(root: &Path) -> Result<String, String> {
    use sha2::{Digest as _, Sha256};
    use std::os::unix::ffi::OsStrExt as _;
    let parent = root.parent().ok_or("the engine folder has no parent")?;
    if !root.symlink_metadata().map_err(text)?.is_dir() {
        return Err("the engine is not a folder".into());
    }
    let mut files = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).map_err(text)? {
            let entry = entry.map_err(text)?;
            let kind = entry.file_type().map_err(text)?;
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file() {
                files.push(entry.path());
            } else {
                return Err(format!("the engine has a link at {}", entry.path().display()));
            }
        }
    }
    files.sort_by(|a, b| a.as_os_str().as_bytes().cmp(b.as_os_str().as_bytes()));
    let mut all = Sha256::new();
    for file in files {
        let path = file.strip_prefix(parent).map_err(|e| e.to_string())?;
        all.update(crate::update::sha256(&file)?);
        all.update(b"  ");
        all.update(path.as_os_str().as_bytes());
        all.update(b"\n");
    }
    Ok(all.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Puts the engine into the running bundle if it is not there, and checks it. Nothing may be loaded
/// after an error. Runs at startup, before any other thread exists.
pub fn prepare() -> Result<(), String> {
    if is_refused() {
        clear_bundle()?;
        return Err(tr("chromium.refused").into());
    }
    let frameworks = frameworks_dir().ok_or(tr("chromium.error.no_bundle"))?;
    place(&frameworks, stored().as_deref(), TREE_SHA256)
}

fn place(frameworks: &Path, stored: Option<&Path>, tree_sha256: &str) -> Result<(), String> {
    let placed = frameworks.join(FRAMEWORK);
    if tree_digest(&placed).is_ok_and(|digest| digest == tree_sha256) {
        return Ok(());
    }
    take_out(frameworks)?;
    let stored = stored.map(|dir| dir.join(FRAMEWORK)).filter(|framework| has_version(framework));
    let stored = stored.ok_or(tr("chromium.error.damaged"))?;
    std::fs::create_dir_all(frameworks).map_err(app_folder)?;
    // -c clones on APFS, so the copy is quick and takes no disk space.
    let out = crate::background::command("/bin/cp").arg("-Rc").arg(&stored).arg(&placed).output();
    let copied = match out.map_err(text)? {
        out if out.status.success() => tree_digest(&placed).and_then(|digest| {
            let is_expected = digest == tree_sha256;
            is_expected.then_some(()).ok_or(tr("chromium.error.damaged").into())
        }),
        out => Err(app_folder(String::from_utf8_lossy(&out.stderr).trim())),
    };
    if copied.is_err() {
        let _ = take_out(frameworks);
    }
    copied
}

/// Removes the engine from the bundle, which makes the bundle's resource seal valid again.
fn take_out(frameworks: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(frameworks.join(FRAMEWORK)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(app_folder(error))
        }
        _ => Ok(()),
    }
}

/// Takes the engine out of the running bundle. Only while this process has not loaded it.
// ponytail: another running cozzle of the same bundle may still use it and then opens no new Chromium
// pages until it restarts; add a lock if people really run several.
pub fn clear_bundle() -> Result<(), String> {
    frameworks_dir().map_or(Ok(()), |frameworks| take_out(&frameworks))
}

/// Deletes the downloaded engine. The profile (sign-ins, site data) stays.
pub fn remove() -> Result<(), String> {
    if is_busy() {
        return Err(tr("chromium.error.busy").into());
    }
    set_work(Work::Idle);
    match store().map(std::fs::remove_dir_all) {
        Some(Err(error)) if error.kind() != std::io::ErrorKind::NotFound => Err(text(error)),
        _ => Ok(()),
    }
}

/// An engine folder with the version this build needs, and no real engine in it.
#[cfg(test)]
fn fake_engine(parent: &Path) -> PathBuf {
    let framework = parent.join(FRAMEWORK);
    std::fs::create_dir_all(framework.join("Resources")).unwrap();
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>\
         <key>CFBundleShortVersionString</key><string>{VERSION}.0</string></dict></plist>"
    );
    std::fs::write(framework.join("Resources/Info.plist"), plist).unwrap();
    std::fs::write(framework.join("code"), "engine").unwrap();
    framework
}

/// Puts a fake engine where a download leaves the real one. Only in a test with its own home.
#[cfg(test)]
pub fn pretend_installed() {
    assert!(crate::test_home::home().is_some(), "never in the user's home");
    let dir = stored().unwrap();
    fake_engine(&dir);
    std::fs::write(dir.join(CREDITS), "notice").unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::fake_engine as engine;
    use crate::cef_runtime::TestFolder as Folder;

    #[test]
    fn the_digest_sees_content_names_and_links() {
        let folder = Folder::new("engine-digest");
        let framework = engine(&folder.0);
        let first = tree_digest(&framework).unwrap();
        std::fs::write(framework.join("code"), "engin3").unwrap();
        assert_ne!(tree_digest(&framework).unwrap(), first);
        std::fs::write(framework.join("code"), "engine").unwrap();
        std::fs::write(framework.join("extra"), "").unwrap();
        assert_ne!(tree_digest(&framework).unwrap(), first);
        std::fs::remove_file(framework.join("extra")).unwrap();
        assert_eq!(tree_digest(&framework).unwrap(), first);
        std::os::unix::fs::symlink("/etc/hosts", framework.join("link")).unwrap();
        assert!(tree_digest(&framework).is_err());
        assert!(tree_digest(&framework.join("code")).is_err(), "a file is no engine");
    }

    #[test]
    fn only_the_expected_engine_stays_in_the_bundle() {
        let folder = Folder::new("engine-place");
        let stored = folder.0.join("store");
        let framework = engine(&stored);
        let digest = tree_digest(&framework).unwrap();
        let bundle = folder.0.join("Frameworks");
        let placed = bundle.join(FRAMEWORK);
        assert!(place(&bundle, None, &digest).is_err(), "nothing is downloaded");
        place(&bundle, Some(&stored), &digest).unwrap();
        assert_eq!(std::fs::read(placed.join("code")).unwrap(), b"engine");
        // A changed file in the bundle is replaced from the store.
        std::fs::write(placed.join("code"), "changed").unwrap();
        place(&bundle, Some(&stored), &digest).unwrap();
        assert_eq!(std::fs::read(placed.join("code")).unwrap(), b"engine");
        // A changed store is refused, and nothing stays that could be loaded.
        std::fs::write(placed.join("code"), "changed").unwrap();
        std::fs::write(framework.join("code"), "changed").unwrap();
        assert!(place(&bundle, Some(&stored), &digest).is_err());
        assert!(!placed.exists());
        // An app folder that cannot be changed is named as the reason.
        let blocked = framework.join("code");
        assert!(take_out(&blocked).is_err());
    }

    #[test]
    fn the_engine_is_not_removed_while_it_is_downloaded() {
        let name = concat!(module_path!(), "::the_engine_is_not_removed_while_it_is_downloaded");
        if crate::test_home::isolated(name).is_none() {
            return;
        }
        pretend_installed();
        set_work(Work::Checking);
        assert!(remove().is_err() && is_installed());
        assert!(install().is_ok() && work() == Work::Checking, "a second download does not start");
        set_work(Work::Idle);
        remove().unwrap();
        assert!(!had_engine());
        remove().expect("nothing to remove is fine");
        // Outside an app bundle there is no place for the engine, and an old one is not even tried.
        assert!(prepare().is_err());
        TEST_DAYS.store(REFUSED_DAYS, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(prepare().unwrap_err(), tr("chromium.refused"));
    }

    #[test]
    fn an_archive_is_checked_before_and_after_unpacking() {
        let folder = Folder::new("engine-unpack");
        let root = folder.0.join(ARCHIVE);
        let digest = tree_digest(&engine(&root.join("Release"))).unwrap();
        for name in [LICENSE, CREDITS] {
            std::fs::write(root.join(name), "notice").unwrap();
        }
        let archive = folder.0.join("engine.tar.bz2");
        let mut tar = crate::background::command("/usr/bin/tar");
        tar.arg("-cjf").arg(&archive).arg("-C").arg(&folder.0).arg(ARCHIVE);
        assert!(tar.status().unwrap().success());
        let sum = crate::update::sha256(&archive).unwrap();
        let store = folder.0.join("store");
        assert!(unpack(&archive, ARCHIVE_SHA256, &digest, &store).is_err());
        assert!(!store.exists(), "nothing is unpacked from an unknown archive");
        assert!(unpack(&archive, &sum, TREE_SHA256, &store).is_err());
        assert_eq!(std::fs::read_dir(&store).unwrap().count(), 0);
        let junk = folder.0.join("junk.tar.bz2");
        std::fs::write(&junk, "junk").unwrap();
        let junk_sum = crate::update::sha256(&junk).unwrap();
        assert!(unpack(&junk, &junk_sum, &digest, &store).is_err());
        assert_eq!(std::fs::read_dir(&store).unwrap().count(), 0);
        // An older engine goes when the new one comes.
        std::fs::create_dir(store.join("157.0.0")).unwrap();
        unpack(&archive, &sum, &digest, &store).unwrap();
        let names = std::fs::read_dir(&store).unwrap().map(|entry| entry.unwrap().file_name());
        assert_eq!(names.collect::<Vec<_>>(), [VERSION]);
        assert!(store.join(VERSION).join(CREDITS).exists());
        // A stray file is no engine and stays; a store that is a link is not touched.
        std::fs::write(store.join(".DS_Store"), "").unwrap();
        unpack(&archive, &sum, &digest, &store).unwrap();
        assert_eq!(folders(&store).unwrap(), [store.join(VERSION)]);
        let link = folder.0.join("link");
        std::os::unix::fs::symlink(&store, &link).unwrap();
        assert!(unpack(&archive, &sum, &digest, &link).is_err());
        assert!(store.join(VERSION).exists());
    }

    #[test]
    fn an_old_engine_is_first_reported_and_then_refused() {
        assert_eq!(age_at(0), Age::Fine);
        assert_eq!(age_at(PUBLISHED + 34 * DAY), Age::Fine);
        assert_eq!(age_at(PUBLISHED + 35 * DAY), Age::Old);
        assert_eq!(age_at(PUBLISHED + 60 * DAY), Age::Refused);
    }

    #[test]
    fn the_archive_is_the_one_for_this_version() {
        assert!(ARCHIVE.starts_with(&format!("cef_binary_{VERSION}+")));
    }
}
