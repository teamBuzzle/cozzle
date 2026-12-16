//! 파일 목록 우클릭 메뉴의 파일 다루기: 만들기·이름 바꾸기·붙여넣기·휴지통.
//! 모든 일은 워크스페이스 폴더 안에서만 한다. 바로가기를 따라 밖으로 나가는 것도 막는다.

use std::fs;
use std::path::{Path, PathBuf};

use crate::i18n::{tr, tr_args};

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
    if is_dir
        && let (Ok(a), Ok(b)) = (dunce::canonicalize(dir), dunce::canonicalize(from))
        && a.starts_with(&b)
    {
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

/// 휴지통으로 보낸다.
pub fn trash(root: &Path, path: &Path) -> Result<(), String> {
    check(root, path)?;
    move_to_trash(path)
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

/// Linux: the desktop's `gio trash`. Windows: the Recycle Bin through the .NET file API, with the
/// path passed in an environment variable so it never becomes script text.
#[cfg(not(target_os = "macos"))]
fn move_to_trash(path: &Path) -> Result<(), String> {
    let mut command = if cfg!(windows) {
        let mut c = crate::background::command("powershell");
        c.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            concat!(
                "Add-Type -AssemblyName Microsoft.VisualBasic;",
                "$p = $env:COZZLE_TRASH_PATH;",
                // The Recycle Bin deletes for good, without a word, what it does not take: too large, on a
                // drive without a bin, or turned off.
                "$d = [IO.DriveInfo][IO.Path]::GetPathRoot($p);",
                "if ($d.DriveType -ne 'Fixed') { exit 1 };",
                "$v = (mountvol $d.Name /L).Trim() -replace '^.*(\\{.*\\}).*$', '$1';",
                "$k = Get-ItemProperty -ErrorAction SilentlyContinue ('HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\BitBucket\\Volume\\' + $v);",
                "if ($k.NukeOnDelete -eq 1) { exit 1 };",
                "foreach ($r in 'HKCU:', 'HKLM:') { if ((Get-ItemProperty -ErrorAction SilentlyContinue ($r + '\\Software\\Microsoft\\Windows\\CurrentVersion\\Policies\\Explorer')).NoRecycleFiles -eq 1) { exit 1 } };",
                "$max = if ($k.MaxCapacity) { 1MB * $k.MaxCapacity } else { $d.TotalSize / 20 };",
                "$size = (Get-ChildItem -LiteralPath $p -Recurse -Force -File -ErrorAction Stop | Measure-Object Length -Sum).Sum;",
                "if ($size -ge $max) { exit 1 };",
                "$fs = [Microsoft.VisualBasic.FileIO.FileSystem];",
                "if (Test-Path -LiteralPath $p -PathType Container) { $fs::DeleteDirectory($p, 'OnlyErrorDialogs', 'SendToRecycleBin') }",
                " else { $fs::DeleteFile($p, 'OnlyErrorDialogs', 'SendToRecycleBin') }",
            ),
        ])
        // The file API takes neither a verbatim (`\\\\?\\`) path nor the forward slashes git prints.
        .env("COZZLE_TRASH_PATH", dunce::simplified(path).components().collect::<std::path::PathBuf>());
        c
    } else {
        let mut c = crate::background::command("gio");
        c.args(["trash", "--"]).arg(path);
        c
    };
    let done = command.status().is_ok_and(|s| s.success());
    done.then_some(())
        .ok_or_else(|| tr("app.files.trash_unsupported").into())
}

/// 이름 자체는 있는지. 깨진 바로가기도 있는 것으로 본다.
fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn same(a: &Path, b: &Path) -> bool {
    matches!((dunce::canonicalize(a), dunce::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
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

/// The SHA-256 over the names and contents at `path`. With `max_bytes` it fails past that size and on
/// anything but files and folders. Without, a link counts by its target and a huge file by its size and time.
pub fn digest(path: &Path, max_bytes: Option<u64>) -> Result<Vec<u8>, String> {
    use sha2::Digest as _;
    const MAX_ENTRIES: usize = 100_000;
    const HUGE: u64 = 64 << 20;
    const TOO_MUCH: &str = "too large to check";
    struct Left(Option<u64>, usize);
    fn add(hash: &mut sha2::Sha256, path: &Path, left: &mut Left) -> Result<(), String> {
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
            let entries: Result<Vec<_>, _> = fs::read_dir(path).map_err(text)?.collect();
            let mut entries = entries.map_err(text)?;
            entries.sort_by_key(|e| e.file_name());
            part(b"d", &(entries.len() as u64).to_le_bytes());
            for entry in entries {
                hash.update(b"n");
                let name = entry.file_name();
                hash.update((name.len() as u64).to_le_bytes());
                hash.update(name.as_encoded_bytes());
                add(hash, &entry.path(), left)?;
            }
        } else if meta.is_file() {
            if left.0.is_none() && meta.len() > HUGE {
                part(b"h", format!("{} {:?}", meta.len(), meta.modified()).as_bytes());
                return Ok(());
            }
            // Hashed apart, so its length does not have to be known first.
            let (mut file, mut own, mut buffer) = (fs::File::open(path).map_err(text)?, sha2::Sha256::new(), vec![0; 64 << 10]);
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
            part(b"l", fs::read_link(path).unwrap_or_default().as_os_str().as_encoded_bytes());
        }
        Ok(())
    }
    let mut hash = sha2::Sha256::new();
    add(&mut hash, path, &mut Left(max_bytes, MAX_ENTRIES))?;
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

    #[cfg(windows)]
    #[test]
    fn the_recycle_bin_takes_a_small_folder() {
        let dir = std::env::temp_dir().join(format!("cozzle-bin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("makes");
        std::fs::write(dir.join("a"), "x").expect("writes");
        super::move_to_trash(&dir).expect("takes it");
        assert!(!dir.exists());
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
