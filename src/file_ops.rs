//! 파일 목록 우클릭 메뉴의 파일 다루기: 만들기·이름 바꾸기·붙여넣기·휴지통.
//! 모든 일은 워크스페이스 폴더 안에서만 한다. 바로가기를 따라 밖으로 나가는 것도 막는다.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

use crate::i18n::{tr, tr_args};
use crate::safe_dir::SafeDir;

/// The answer when something is no longer what the user was asked about.
pub const CHANGED: &str = "it changed while the user was asked; try again";

/// 새 이름을 확인하고 앞뒤 빈칸을 뗀 이름을 돌려준다.
pub fn validate_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(tr("app.files.name_empty").into());
    }
    if name == "." || name == ".." {
        return Err(tr("app.files.name_dots").into());
    }
    if name.contains(['/', '\\', '\0']) {
        return Err(tr("app.files.name_slash").into());
    }
    Ok(name)
}

/// 이름이 겹치지 않는 자리. 겹치면 확장자 앞에 " copy", " copy 2"…를 붙인다.
pub fn free_name(dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    let first = dir.join(name);
    if !exists(&first) {
        return first;
    }
    // 폴더와 점으로 시작하는 이름(.env)은 확장자가 없다고 본다.
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 && !is_dir => name.split_at(i),
        _ => (name, ""),
    };
    (1..)
        .map(|n| match n {
            1 => dir.join(format!("{stem} copy{ext}")),
            n => dir.join(format!("{stem} copy {n}{ext}")),
        })
        .find(|p| !exists(p))
        .expect("빈 이름은 언젠가 나온다")
}

/// `path`가 `from`이거나 그 안이면 그 자리를 `to`로 옮긴 경로. 아니면 그대로.
pub fn repath(path: &Path, from: &Path, to: &Path) -> PathBuf {
    match path.strip_prefix(from) {
        Ok(rest) if rest.as_os_str().is_empty() => to.to_path_buf(),
        Ok(rest) => to.join(rest),
        Err(_) => path.to_path_buf(),
    }
}

/// `dir` 안에 새 파일이나 폴더를 만든다.
pub fn create(root: &Path, dir: &Path, name: &str, is_dir: bool) -> Result<PathBuf, String> {
    let path = dir.join(validate_name(name)?);
    check(root, &path)?;
    if exists(&path) {
        return Err(already(&path));
    }
    let made = if is_dir {
        fs::create_dir(&path)
    } else {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map(|_| ())
    };
    made.map_err(|e| e.to_string())?;
    Ok(path)
}

/// 같은 폴더 안에서 이름을 바꾼다.
pub fn rename(root: &Path, path: &Path, name: &str) -> Result<PathBuf, String> {
    check(root, path)?;
    let parent = path
        .parent()
        .ok_or_else(|| tr("app.files.outside").to_owned())?;
    let to = parent.join(validate_name(name)?);
    // 대소문자만 바꾸면 같은 파일이 이미 있는 것처럼 보인다.
    if exists(&to) && !same(path, &to) {
        return Err(already(&to));
    }
    fs::rename(path, &to).map_err(|e| e.to_string())?;
    Ok(to)
}

/// `from`을 `dir` 안으로 복사하거나(`cut`이면) 옮긴다. 이름이 겹치면 " copy"를 붙인다.
pub fn paste(root: &Path, from: &Path, dir: &Path, cut: bool) -> Result<PathBuf, String> {
    check(root, from)?;
    let name = from
        .file_name()
        .ok_or_else(|| tr("app.files.outside").to_owned())?;
    check(root, &dir.join(name))?;
    if cut && from.parent() == Some(dir) {
        return Ok(from.to_path_buf());
    }
    let is_dir = fs::symlink_metadata(from)
        .map_err(|e| e.to_string())?
        .is_dir();
    if is_dir && is_in(dir, from) {
        return Err(tr("app.files.into_itself").into());
    }
    let to = free_name(dir, &name.to_string_lossy(), is_dir);
    if cut {
        fs::rename(from, &to)
    } else {
        // Half a copy would be in the way of the next try. `to` was free.
        copy_all(from, &to).inspect_err(|_| {
            fs::remove_dir_all(&to).ok();
        })
    }
    .map_err(|e| e.to_string())?;
    Ok(to)
}

/// Whether the folder `dir` is `folder` or somewhere in it.
fn is_in(dir: &Path, folder: &Path) -> bool {
    matches!((dunce::canonicalize(dir), dunce::canonicalize(folder)), (Ok(a), Ok(b)) if a.starts_with(&b))
}

/// The folder of the real path `path`, reached through no link, and its name there.
fn open_parent(path: &Path) -> Result<(SafeDir, &OsStr), String> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(tr("app.files.outside").into());
    };
    Ok((SafeDir::open(dir).map_err(|e| e.to_string())?, name))
}

/// Copies `from` to the free place `to`, both real paths as for `copy_only`. Fails when the copy does not hold what the
/// `digest` `allowed` stands for, and leaves it there then.
pub fn copy_checked(from: &Path, to: &Path, allowed: &[u8]) -> Result<(), String> {
    let (folder, name) = open_parent(to)?;
    let folder = folder.keep().map_err(|e| e.to_string())?;
    if walk(from, Some((&folder, name)), None)? == allowed { Ok(()) } else { Err(CHANGED.into()) }
}

/// Copies `from` to `to`, which is free, if the copy holds what the `digest` `allowed` stands for. Both are real
/// paths (`real_place`), so a link that took the place of a folder since then is not followed. On an error nothing
/// is left there. Slow for much content, so never call it on the UI thread.
pub fn copy_only(from: &Path, to: &Path, allowed: &[u8]) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    let (folder, name) = open_parent(to)?;
    let folder = folder.keep().map_err(text)?;
    if fs::symlink_metadata(from).map_err(text)?.is_dir() && to.parent().is_some_and(|dir| is_in(dir, from)) {
        return Err(tr("app.files.into_itself").into());
    }
    // It gets its name only once it is known to be the right one.
    let part = OsString::from(format!(".cozzle-copy-{}", crate::ipc::token()));
    let copy = || {
        if walk(from, Some((&folder, &part)), None)? != allowed {
            return Err(CHANGED.into());
        }
        folder.move_new(&part, &folder, name).map_err(|e| not_moved(&e, to))
    };
    copy().inspect_err(|_| {
        folder.remove_all(&part).ok();
    })
}

/// Moves `from` to `to` or gives it that name. Both are real paths, as for `copy_only`, and nothing is replaced. It
/// goes as it is: nothing is read, and nothing is lost when its content changed since then.
pub fn move_only(from: &Path, to: &Path) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    if from == to {
        return Ok(());
    }
    let ((source, name), (folder, new)) = (open_parent(from)?, open_parent(to)?);
    let (source, folder) = (source.keep().map_err(text)?, folder.keep().map_err(text)?);
    if fs::symlink_metadata(from).map_err(text)?.is_dir() && to.parent().is_some_and(|dir| is_in(dir, from)) {
        return Err(tr("app.files.into_itself").into());
    }
    match source.move_new(name, &folder, new) {
        // Some systems find the file itself there when only the case of its name changes.
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && same(from, to) => {
            source.move_into(name, &folder, new).map_err(text)
        }
        done => done.map_err(|e| not_moved(&e, to)),
    }
}

/// Why `SafeDir::move_new` did not give something the path `to`.
fn not_moved(error: &std::io::Error, to: &Path) -> String {
    if error.kind() == std::io::ErrorKind::AlreadyExists { already(to) } else { error.to_string() }
}

/// Sends `path` to the Trash. Slow where a program does it, so never call it on the UI thread.
pub fn trash(root: &Path, path: &Path) -> Result<(), String> {
    check(root, path)?;
    #[cfg(test)]
    if let Some(bin) = FAKE_TRASH.with_borrow(Clone::clone) {
        return fs::rename(path, bin.join(path.file_name().unwrap_or_default())).map_err(|e| e.to_string());
    }
    move_to_trash(path)
}

#[cfg(test)]
thread_local! {
    /// The folder that stands in for the Trash on this test thread.
    pub(crate) static FAKE_TRASH: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

#[cfg(target_os = "macos")]
fn move_to_trash(path: &Path) -> Result<(), String> {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2_foundation::{NSError, NSString, NSURL};

    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let class = AnyClass::get(c"NSFileManager").ok_or(tr("app.files.trash_unsupported"))?;
    // SAFETY: Foundation의 NSFileManager. trashItemAtURL:resultingItemURL:error:는 BOOL을 돌려주고
    // 실패하면 NSError를 채운다. 옮긴 자리는 받지 않는다.
    let done: Result<(), Retained<NSError>> = unsafe {
        let manager: Retained<AnyObject> = msg_send![class, defaultManager];
        msg_send![
            &manager,
            trashItemAtURL: &*url,
            resultingItemURL: std::ptr::null_mut::<*mut NSURL>(),
            error: _
        ]
    };
    done.map_err(|e| e.localizedDescription().to_string())
}

/// The desktop's `gio trash`.
#[cfg(not(any(target_os = "macos", windows)))]
fn move_to_trash(path: &Path) -> Result<(), String> {
    let done = crate::background::command("gio").args(["trash", "--"]).arg(path).status();
    let is_moved = done.is_ok_and(|s| s.success());
    is_moved.then_some(()).ok_or_else(|| tr("app.files.trash_unsupported").into())
}

/// The Recycle Bin.
#[cfg(windows)]
fn move_to_trash(path: &Path) -> Result<(), String> {
    // The shell takes neither a verbatim (`\\?\`) path nor the forward slashes git prints.
    let path = dunce::simplified(path).components().collect::<PathBuf>();
    let is_moved = !is_too_long(&path) && bin_takes(&path) && crate::recycle_win::recycle(&path) && !exists(&path);
    is_moved.then_some(()).ok_or_else(|| tr("app.files.trash_unsupported").into())
}

/// Whether the shell cannot name `path`. The Recycle Bin does not keep such a file.
#[cfg(windows)]
fn is_too_long(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt as _;
    /// `MAX_PATH`, with the zero at the end.
    const LIMIT: usize = 260;
    path.as_os_str().encode_wide().count() >= LIMIT
}

/// Whether the Recycle Bin keeps `path`. The shell deletes for good what the bin does not take: too large, on a
/// drive without a bin, or turned off. `recycle` stops that too, by what the shell itself tells. The path goes in
/// an environment variable, so it never becomes script text.
#[cfg(windows)]
fn bin_takes(path: &Path) -> bool {
    let script = concat!(
        "$p = $env:COZZLE_TRASH_PATH;",
        "$d = [IO.DriveInfo][IO.Path]::GetPathRoot($p);",
        "if ($d.DriveType -ne 'Fixed') { exit 1 };",
        "$v = (mountvol $d.Name /L).Trim() -replace '^.*(\\{.*\\}).*$', '$1';",
        "$k = Get-ItemProperty -ErrorAction SilentlyContinue ('HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\BitBucket\\Volume\\' + $v);",
        "if ($k.NukeOnDelete -eq 1) { exit 1 };",
        "foreach ($r in 'HKCU:', 'HKLM:') { if ((Get-ItemProperty -ErrorAction SilentlyContinue ($r + '\\Software\\Microsoft\\Windows\\CurrentVersion\\Policies\\Explorer')).NoRecycleFiles -eq 1) { exit 1 } };",
        "$max = if ($k.MaxCapacity) { 1MB * $k.MaxCapacity } else { $d.TotalSize / 20 };",
        "$size = (Get-ChildItem -LiteralPath $p -Recurse -Force -File -ErrorAction Stop | Measure-Object Length -Sum).Sum;",
        "if ($size -ge $max) { exit 1 };",
        "exit 0",
    );
    crate::background::command("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("COZZLE_TRASH_PATH", path)
        .stdin(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// 이름 자체는 있는지. 깨진 바로가기도 있는 것으로 본다.
fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Whether both are one entry of a folder, written in two ways. A link and what it leads to are two, and so are two
/// hard links of one file.
fn same(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let (Ok(at), Ok(there)) = (fs::symlink_metadata(a), fs::symlink_metadata(b)) else { return false };
        let has_one_name = at.is_dir() || at.nlink() == 1;
        (at.dev(), at.ino()) == (there.dev(), there.ino()) && (has_one_name || differs_in_case(a, b))
    }
    #[cfg(not(unix))]
    {
        let is_link = |path: &Path| fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
        !is_link(a) && !is_link(b) && matches!((dunce::canonicalize(a), dunce::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
    }
}

/// Whether `b` is the name of `a` in another case, and no entry of its own beside it.
#[cfg(unix)]
fn differs_in_case(a: &Path, b: &Path) -> bool {
    let low = |path: &Path| path.file_name().map(|name| name.to_string_lossy().to_lowercase());
    let is_listed = |mut all: fs::ReadDir| all.any(|e| e.is_ok_and(|e| Some(e.file_name().as_os_str()) == b.file_name()));
    a.parent() == b.parent()
        && low(a) == low(b)
        && b.parent().is_some_and(|dir| fs::read_dir(dir).is_ok_and(|all| !is_listed(all)))
}

fn already(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    tr_args("app.files.exists", &[("name", &name)])
}

/// `path`의 부모 폴더가 실제로 `root` 안(같은 자리 포함)에 있고, `path`가 `root` 자신이 아닌지 본다.
/// Git's own folder is refused: what lies there runs as hooks.
pub fn check(root: &Path, path: &Path) -> Result<(), String> {
    real_place(root, path).map(|_| ())
}

/// Where `path` really is, with every link on the way to it followed but not `path` itself.
pub fn real_place(root: &Path, path: &Path) -> Result<PathBuf, String> {
    let find = || {
        let name = path.file_name().filter(|n| *n != "..")?;
        let real = dunce::canonicalize(path.parent()?).ok()?.join(name);
        let root = dunce::canonicalize(root).ok()?;
        let inside = real.strip_prefix(&root).ok().filter(|rest| !rest.as_os_str().is_empty())?;
        let has_git = |rest: &Path| rest.components().any(|c| {
            c.as_os_str().to_string_lossy().trim_end_matches(['.', ' ']).eq_ignore_ascii_case(".git")
        });
        // Windows also takes a short name, such as `GIT~1`, and drops dots and spaces at the end.
        let is_git =
            has_git(inside) || dunce::canonicalize(path).is_ok_and(|full| full.strip_prefix(&root).is_ok_and(has_git));
        (!is_git).then_some(real)
    };
    find().ok_or_else(|| tr("app.files.outside").into())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// What `digest` gives for a file whose content has the SHA-256 `content`.
pub fn file_digest(content: &[u8]) -> Vec<u8> {
    use sha2::Digest as _;
    let mut hash = sha2::Sha256::new();
    hash.update(b"f");
    hash.update((content.len() as u64).to_le_bytes());
    hash.update(content);
    hash.finalize().to_vec()
}

/// The `digest` of a file that holds `bytes`, as text.
pub fn content_id(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    hex(&file_digest(&sha2::Sha256::digest(bytes)))
}

/// The SHA-256 over the names and contents at `path`. With `max_bytes` it fails past that size and on
/// anything but files and folders. Without, a link counts by its target. Reads all of it, however large, so never call
/// it on the UI thread.
pub fn digest(path: &Path, max_bytes: Option<u64>) -> Result<Vec<u8>, String> {
    walk(path, None, max_bytes)
}

/// The `digest` of `path`, or of the copy of it that gets the free name `to` in an open folder. A copy needs a real
/// path. It is written through no link, also when one takes the place of a folder meanwhile.
fn walk(path: &Path, to: Option<(&SafeDir, &OsStr)>, max_bytes: Option<u64>) -> Result<Vec<u8>, String> {
    use sha2::Digest as _;
    const MAX_ENTRIES: usize = 100_000;
    const TOO_MUCH: &str = "too large to check";
    struct Left(Option<u64>, usize);
    fn add(
        hash: &mut sha2::Sha256,
        path: &Path,
        to: Option<(&SafeDir, &OsStr)>,
        left: &mut Left,
    ) -> Result<(), String> {
        use std::io::Read as _;
        let text = |e: std::io::Error| format!("{}: {e}", path.display());
        left.1 = left.1.checked_sub(1).ok_or(TOO_MUCH)?;
        let meta = fs::symlink_metadata(path).map_err(text)?;
        let mut part = |kind: &[u8], data: &[u8]| {
            hash.update(kind);
            hash.update((data.len() as u64).to_le_bytes());
            hash.update(data);
        };
        if meta.is_dir() {
            let made = to.map(|(folder, name)| folder.create_dir(name).and_then(|()| folder.child(name)?.keep()));
            let copy = made.transpose().map_err(text)?;
            let entries: Result<Vec<_>, _> = fs::read_dir(path).map_err(text)?.collect();
            let mut entries = entries.map_err(text)?;
            entries.sort_by_key(|e| e.file_name());
            part(b"d", &(entries.len() as u64).to_le_bytes());
            for entry in entries {
                hash.update(b"n");
                let name = entry.file_name();
                hash.update((name.len() as u64).to_le_bytes());
                hash.update(name.as_encoded_bytes());
                add(hash, &entry.path(), copy.as_ref().map(|copy| (copy, &*name)), left)?;
            }
            // Still the folder and no link.
            to.map(|(folder, name)| folder.child(name)).transpose().map_err(text)?;
        } else if meta.is_file() {
            let file = match to {
                Some((folder, name)) => {
                    let (source, from) = open_parent(path)?;
                    folder.copy_file(&source, from, name).and_then(|()| folder.read(name))
                }
                None => fs::File::open(path),
            };
            // Hashed apart, so its length does not have to be known first.
            let (mut file, mut own, mut buffer) = (file.map_err(text)?, sha2::Sha256::new(), vec![0; 64 << 10]);
            loop {
                let read = file.read(&mut buffer).map_err(text)?;
                if read == 0 {
                    break;
                }
                if let Some(bytes) = &mut left.0 {
                    *bytes = bytes.checked_sub(read as u64).ok_or(TOO_MUCH)?;
                }
                own.update(&buffer[..read]);
            }
            part(b"f", &own.finalize());
        } else if left.0.is_some() {
            return Err(format!("{} is not a regular file", path.display()));
        } else {
            let target = fs::read_link(path).unwrap_or_default();
            if let Some((folder, name)) = to {
                // Reading a pipe or a device can wait forever.
                if !meta.is_symlink() {
                    return Err(format!("{} is not a file or folder", path.display()));
                }
                folder.link(target.as_os_str(), name).map_err(text)?;
            }
            part(b"l", target.as_os_str().as_encoded_bytes());
        }
        Ok(())
    }
    let mut hash = sha2::Sha256::new();
    add(&mut hash, path, to, &mut Left(max_bytes, MAX_ENTRIES))?;
    Ok(hash.finalize().to_vec())
}

/// 폴더째 복사한다. 바로가기는 따라가지 않고 바로가기로 만든다.
fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if meta.file_type().is_symlink() {
        #[cfg(unix)]
        return std::os::unix::fs::symlink(fs::read_link(from)?, to);
        // Elsewhere a link cannot be recreated as is, and following it would copy files from
        // outside the workspace, so it is skipped.
        #[cfg(not(unix))]
        return Ok(());
    }
    if meta.is_file() {
        return fs::copy(from, to).map(|_| ());
    }
    // Reading a pipe or a device can wait forever.
    if !meta.is_dir() {
        return Err(std::io::Error::other(format!("{} is not a file or folder", from.display())));
    }
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        copy_all(&entry.path(), &to.join(entry.file_name()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "cozzle-file-ops-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dunce::canonicalize(&dir).unwrap()
    }

    /// Whether the Recycle Bin holds what was at `path`: each item there has an `$I` file with its old path.
    #[cfg(windows)]
    fn is_in_bin(path: &Path) -> bool {
        use std::os::windows::ffi::OsStrExt as _;
        let old: Vec<u8> = path.as_os_str().encode_wide().flat_map(u16::to_le_bytes).collect();
        let drive = path.ancestors().last().expect("an absolute path");
        // The folders of other users cannot be read.
        let users = fs::read_dir(drive.join("$Recycle.Bin")).expect("the drive has a bin").flatten();
        let items = users.filter_map(|user| fs::read_dir(user.path()).ok()).flatten().flatten();
        items
            .filter(|item| item.file_name().to_string_lossy().starts_with("$I"))
            .any(|item| fs::read(item.path()).is_ok_and(|info| info.windows(old.len()).any(|part| part == old)))
    }

    #[cfg(windows)]
    #[test]
    fn the_recycle_bin_keeps_a_file_and_a_folder() {
        let dir = temp();
        let (file, folder) = (dir.join("a file.txt"), dir.join("folder"));
        fs::write(&file, "x").expect("writes");
        fs::create_dir(&folder).expect("makes");
        fs::write(folder.join("inner"), "x").expect("writes");
        for path in [&file, &folder] {
            assert_eq!(super::move_to_trash(path), Ok(()));
            assert!(!path.exists() && is_in_bin(path), "{}", path.display());
        }
        fs::remove_dir_all(dir).expect("removes");
    }

    /// The bin deletes for good what it cannot name, unless it is not asked.
    #[cfg(windows)]
    #[test]
    fn a_path_too_long_for_the_recycle_bin_is_never_lost() {
        let dir = temp();
        let long = |parts: usize| (0..parts).fold(dir.join(format!("top{parts}")), |p, _| p.join("x".repeat(60)));
        // Too long by itself, and short enough here but not under the bin's own folder.
        let (deep, close) = (long(5), long(3));
        for folder in [&deep, &close] {
            fs::create_dir_all(folder).expect("makes");
            fs::write(folder.join("kept.txt"), "x").expect("writes");
        }
        let file = deep.join("kept.txt");
        assert!(super::move_to_trash(&file).is_err());
        assert!(file.is_file());
        for (top, file) in [(dir.join("top5"), file), (dir.join("top3"), close.join("kept.txt"))] {
            let moved = super::move_to_trash(&top);
            assert_eq!(moved.is_ok(), !file.exists(), "{moved:?}");
            assert!(file.is_file() || is_in_bin(&top), "{} is gone for good", top.display());
        }
        fs::remove_dir_all(dir).expect("removes");
    }

    #[test]
    fn validates_names() {
        assert_eq!(validate_name("  a.txt "), Ok("a.txt"));
        assert!(validate_name("").is_err());
        assert!(validate_name("   ").is_err());
        assert!(validate_name(".").is_err());
        assert!(validate_name("..").is_err());
        assert!(validate_name("a/b").is_err());
        assert!(validate_name("a\\b").is_err());
        assert_eq!(validate_name(".env"), Ok(".env"));
    }

    #[test]
    fn names_collisions_with_copy() {
        let dir = temp();
        assert_eq!(free_name(&dir, "a.txt", false), dir.join("a.txt"));
        fs::write(dir.join("a.txt"), "").unwrap();
        assert_eq!(free_name(&dir, "a.txt", false), dir.join("a copy.txt"));
        fs::write(dir.join("a copy.txt"), "").unwrap();
        assert_eq!(free_name(&dir, "a.txt", false), dir.join("a copy 2.txt"));
        fs::write(dir.join(".env"), "").unwrap();
        assert_eq!(free_name(&dir, ".env", false), dir.join(".env copy"));
        fs::create_dir(dir.join("v1.2")).unwrap();
        assert_eq!(free_name(&dir, "v1.2", true), dir.join("v1.2 copy"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn repaths_moved_items() {
        let (from, to) = (Path::new("/w/a"), Path::new("/w/b"));
        assert_eq!(repath(Path::new("/w/a"), from, to), PathBuf::from("/w/b"));
        assert_eq!(
            repath(Path::new("/w/a/x.rs"), from, to),
            PathBuf::from("/w/b/x.rs")
        );
        assert_eq!(repath(Path::new("/w/ab"), from, to), PathBuf::from("/w/ab"));
    }

    #[test]
    fn creates_renames_and_pastes_inside_root() {
        let root = temp();
        let dir = create(&root, &root, "src", true).unwrap();
        let file = create(&root, &dir, "main.rs", false).unwrap();
        fs::write(&file, "fn main() {}").unwrap();
        assert!(create(&root, &dir, "main.rs", false).is_err());

        let renamed = rename(&root, &file, "lib.rs").unwrap();
        assert_eq!(renamed, dir.join("lib.rs"));
        assert!(!file.exists());
        // 대소문자만 바꾸는 이름도 된다.
        let upper = rename(&root, &renamed, "Lib.rs").unwrap();
        assert!(upper.exists());
        let renamed = rename(&root, &upper, "lib.rs").unwrap();

        // 복사: 같은 폴더면 " copy"가 붙는다.
        let copy = paste(&root, &renamed, &dir, false).unwrap();
        assert_eq!(copy, dir.join("lib copy.rs"));
        assert_eq!(fs::read_to_string(&copy).unwrap(), "fn main() {}");

        // 폴더째 복사하고, 폴더를 제 안으로는 못 넣는다.
        let dup = paste(&root, &dir, &root, false).unwrap();
        assert_eq!(dup, root.join("src copy"));
        assert!(dup.join("lib.rs").exists());
        assert!(paste(&root, &dir, &dup, false).is_ok());
        assert!(paste(&root, &dir, &dir, true).is_err());

        // 잘라내 옮기기.
        let moved = paste(&root, &copy, &root, true).unwrap();
        assert_eq!(moved, root.join("lib copy.rs"));
        assert!(!copy.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_copy_holds_only_what_was_allowed() {
        let root = temp();
        for dir in ["dir/deep", "to"] {
            fs::create_dir_all(root.join(dir)).expect("makes");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink("deep", root.join("dir/link")).expect("links");
        let is_empty = |dir: &str| fs::read_dir(root.join(dir)).expect("reads").next().is_none();
        for (name, file) in [("a.txt", "a.txt"), ("dir", "dir/deep/b.txt")] {
            let (from, to, file) = (root.join(name), root.join("to").join(name), root.join(file));
            fs::write(&file, "allowed").expect("writes");
            let allowed = digest(&from, None).expect("reads");
            fs::write(&file, "another").expect("writes");
            assert_eq!(copy_only(&from, &to, &allowed), Err(CHANGED.to_owned()), "{name}");
            assert!(is_empty("to"), "{name}: nothing is left");
            fs::write(&file, "allowed").expect("writes");
            copy_only(&from, &to, &allowed).expect(name);
            assert_eq!(digest(&to, None).expect("reads"), allowed, "{name}");
            assert_eq!(copy_only(&from, &to, &allowed), Err(already(&to)), "{name} is there");
            // Away from the next one.
            fs::rename(&to, root.join(format!("done-{name}"))).expect("moves");
        }
        let dir = root.join("dir");
        let allowed = digest(&dir, None).expect("reads");
        assert_eq!(copy_only(&dir, &dir.join("deep/dir"), &allowed), Err(tr("app.files.into_itself").into()));
        // The folder leads somewhere else by now.
        #[cfg(unix)]
        {
            fs::rename(root.join("to"), root.join("other")).expect("moves");
            std::os::unix::fs::symlink("other", root.join("to")).expect("links");
            let allowed = digest(&root.join("a.txt"), None).expect("reads");
            assert!(copy_only(&root.join("a.txt"), &root.join("to/a.txt"), &allowed).is_err());
            assert!(is_empty("other"));
        }
        fs::remove_dir_all(root).expect("removes");
    }

    /// A program that can write in the folder puts a link in the place of one that is being copied.
    #[cfg(unix)]
    #[test]
    fn a_copy_writes_only_into_the_folder_that_was_allowed() {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        use std::sync::atomic::{AtomicBool, Ordering};
        let root = temp();
        for dir in ["dir/deep", "to", "outside"] {
            fs::create_dir_all(root.join(dir)).expect("makes");
        }
        for n in 0..1_000 {
            fs::write(root.join(format!("dir/deep/{n}")), "allowed").expect("writes");
        }
        // A clean-up that went through the link would find these.
        let others = [0, 500, 999].map(|n| root.join(format!("outside/{n}")));
        for other in &others {
            fs::write(other, "mine").expect("writes");
        }
        let (from, to, link) = (root.join("dir"), root.join("to/dir"), root.join("link"));
        let allowed = digest(&from, None).expect("reads");
        // The copy can be faster than the other program.
        let is_swapped = (0..50).any(|_| {
            fs::remove_file(&link).ok();
            std::os::unix::fs::symlink(root.join("outside"), &link).expect("links");
            let is_done = AtomicBool::new(false);
            let swap = || {
                while !is_done.load(Ordering::Relaxed) {
                    let parts = fs::read_dir(root.join("to")).expect("reads").flatten();
                    for deep in parts.map(|part| part.path().join("deep")) {
                        if renameat_with(CWD, &link, CWD, &deep, RenameFlags::EXCHANGE).is_ok() {
                            return true;
                        }
                    }
                }
                false
            };
            let (is_swapped, copied) = std::thread::scope(|scope| {
                let other = scope.spawn(swap);
                let copied = copy_only(&from, &to, &allowed);
                is_done.store(true, Ordering::Relaxed);
                (other.join().expect("runs"), copied)
            });
            assert_eq!(fs::read_dir(root.join("outside")).expect("reads").count(), others.len());
            assert!(others.iter().all(|other| fs::read(other).expect("reads") == b"mine"), "outside the folder");
            // A swap after the folder was done is a change to a finished copy.
            let is_in_time = is_swapped && copied.is_err();
            if is_in_time {
                assert!(fs::read_dir(root.join("to")).expect("reads").next().is_none(), "nothing is left");
            }
            fs::remove_dir_all(&to).ok();
            fs::remove_dir_all(&link).ok();
            is_in_time
        });
        assert!(is_swapped, "the link never came in time");
        fs::remove_dir_all(root).expect("removes");
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_keeps_links_rights_and_attributes() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = temp();
        fs::create_dir_all(root.join("dir/deep")).expect("makes");
        let program = root.join("dir/deep/run.sh");
        fs::write(&program, "echo\n").expect("writes");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o750)).expect("sets");
        std::os::unix::fs::symlink("deep/run.sh", root.join("dir/link")).expect("links");
        #[cfg(target_os = "macos")]
        rustix::fs::setxattr(&program, "cozzle.test", b"kept", rustix::fs::XattrFlags::empty()).expect("sets");
        let allowed = digest(&root.join("dir"), None).expect("reads");
        copy_only(&root.join("dir"), &root.join("copy"), &allowed).expect("copies");
        let copy = root.join("copy/deep/run.sh");
        assert_eq!(fs::metadata(&copy).expect("there").permissions().mode() & 0o777, 0o750);
        assert_eq!(fs::read_link(root.join("copy/link")).expect("a link"), Path::new("deep/run.sh"));
        #[cfg(target_os = "macos")]
        {
            let mut value = [0; 4];
            assert_eq!(rustix::fs::getxattr(&copy, "cozzle.test", &mut value).expect("there"), 4);
            assert_eq!(&value, b"kept");
        }
        fs::remove_dir_all(root).expect("removes");
    }

    /// Windows keeps there that a file came from the web.
    #[cfg(windows)]
    #[test]
    fn a_copy_keeps_the_other_streams_of_a_file() {
        let root = temp();
        fs::write(root.join("a.txt"), "text").expect("writes");
        fs::write(root.join("a.txt:Zone.Identifier"), "kept").expect("writes");
        let allowed = digest(&root.join("a.txt"), None).expect("reads");
        copy_only(&root.join("a.txt"), &root.join("b.txt"), &allowed).expect("copies");
        assert_eq!(fs::read(root.join("b.txt:Zone.Identifier")).expect("there"), b"kept");
        assert_eq!(fs::read_dir(&root).expect("reads").count(), 2, "nothing else is left");
        fs::remove_dir_all(root).expect("removes");
    }

    #[test]
    fn a_large_file_counts_by_its_content_too() {
        use std::io::Write as _;
        let root = temp();
        let (from, to) = (root.join("large"), root.join("copy"));
        let mut large = fs::File::create(&from).expect("makes");
        large.set_len(65 << 20).expect("grows");
        large.set_modified(std::time::UNIX_EPOCH).expect("sets");
        let allowed = digest(&from, None).expect("reads");
        // The same size and time.
        large.write_all(b"another").expect("writes");
        large.set_modified(std::time::UNIX_EPOCH).expect("sets");
        assert_eq!(copy_only(&from, &to, &allowed), Err(CHANGED.to_owned()));
        assert!(!to.exists());
        fs::remove_dir_all(root).expect("removes");
    }

    #[test]
    fn a_move_goes_only_where_it_was_allowed_and_replaces_nothing() {
        let root = temp();
        for dir in ["from/dir", "to"] {
            fs::create_dir_all(root.join(dir)).expect("makes");
        }
        let [from, to] = ["from", "to"].map(|dir| root.join(dir).join("a.txt"));
        fs::write(&from, "mine").expect("writes");
        fs::write(&to, "there").expect("writes");
        assert_eq!(move_only(&from, &to), Err(already(&to)));
        assert_eq!(fs::read_to_string(&to).expect("reads"), "there");
        assert_eq!(move_only(&from, &from), Ok(()));
        move_only(&from, &from.with_file_name("A.txt")).expect("only the case differs");
        move_only(&root.join("from/A.txt"), &root.join("to/b.txt")).expect("moves");
        let into_itself = move_only(&root.join("from"), &root.join("from/dir/from"));
        assert_eq!(into_itself, Err(tr("app.files.into_itself").into()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            // A link does not take the place of what it leads to.
            symlink("a.txt", root.join("to/link")).expect("links");
            assert_eq!(move_only(&root.join("to/link"), &to), Err(already(&to)));
            assert!(rename(&root, &root.join("to/link"), "a.txt").is_err());
            assert_eq!(fs::read_to_string(&to).expect("reads"), "there");
            // Nor does the name of another hard link of the same file count as its own.
            fs::hard_link(&to, root.join("to/second")).expect("links");
            assert_eq!(move_only(&root.join("to/second"), &to), Err(already(&to)));
            assert!(rename(&root, &root.join("to/second"), "a.txt").is_err());
            move_only(&root.join("to/second"), &root.join("to/Second")).expect("only the case differs");
            // Each folder leads somewhere else by now.
            fs::create_dir(root.join("other")).expect("makes");
            fs::write(root.join("other/c.txt"), "other").expect("writes");
            fs::remove_dir_all(root.join("from")).expect("removes");
            symlink("other", root.join("from")).expect("links");
            assert!(move_only(&root.join("from/c.txt"), &root.join("to/c.txt")).is_err());
            assert!(move_only(&to, &root.join("from/a.txt")).is_err());
            assert!(root.join("other/c.txt").is_file() && to.is_file());
        }
        fs::remove_dir_all(root).expect("removes");
    }

    /// Reading a pipe waits for a writer that may never come.
    #[cfg(unix)]
    #[test]
    fn a_pipe_is_not_copied() {
        let root = temp();
        fs::create_dir(root.join("dir")).unwrap();
        let made = std::process::Command::new("mkfifo").arg(root.join("dir/pipe")).status().expect("mkfifo runs");
        assert!(made.success());
        fs::create_dir(root.join("to")).unwrap();
        assert!(paste(&root, &root.join("dir"), &root.join("to"), false).is_err());
        assert!(!root.join("to/dir").exists(), "no half copy");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_outside_root() {
        let root = temp();
        let outside = temp();
        fs::write(outside.join("x"), "").unwrap();
        assert!(create(&root, &outside, "a", false).is_err());
        assert!(create(&root, &root, "..", true).is_err());
        assert!(rename(&root, &root, "renamed").is_err());
        assert!(create(&root, &root, ".GIT. ", true).is_err(), "Windows makes `.git` of it");
        assert!(paste(&root, &outside.join("x"), &root, false).is_err());
        assert!(trash(&root, &root).is_err());
        assert!(trash(&root, &outside.join("x")).is_err());
        #[cfg(unix)]
        {
            // 바로가기로 밖을 가리키는 폴더 안에도 만들지 않는다.
            std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
            assert!(create(&root, &root.join("link"), "a", false).is_err());
        }
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }
}
