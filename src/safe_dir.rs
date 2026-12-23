//! A folder that stays the one that was opened, and the files below it, reached without following links.
//!
//! A path that was checked can lead elsewhere a moment later, when a program puts a link in its place. So
//! nothing here goes back to the path: on macOS and Linux every step starts at the open folder. Windows has
//! no such calls in its public interface; there the open folder cannot be moved or removed, and what was
//! opened in it has to be where its name says.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::Path;

use crate::sftp::Kind;

/// What is at a name itself, with its size.
pub struct Found {
    pub kind: Kind,
    pub size: u64,
}

pub use imp::SafeDir;

impl SafeDir {
    /// The folder `rel` below this one, with `/` between the names. Empty for this folder itself.
    pub fn folder(&self, rel: &str) -> io::Result<SafeDir> {
        let mut dir = self.again()?;
        for name in rel.split('/').filter(|n| !n.is_empty()) {
            dir = dir.child(name)?;
        }
        Ok(dir)
    }

    /// What is in this folder.
    pub fn entries(&self) -> io::Result<Vec<(OsString, Found)>> {
        let mut all = Vec::new();
        for name in self.names()? {
            // None: removed since.
            if let Some(found) = self.find(&name)? {
                all.push((name, found));
            }
        }
        Ok(all)
    }

    /// Replaces what has the name `to`, a link itself and not what it leads to.
    pub fn rename(&self, from: &OsStr, to: &OsStr) -> io::Result<()> {
        self.move_into(from, self, to)
    }

    /// Opens a plain file to read it.
    pub fn read(&self, name: &OsStr) -> io::Result<File> {
        plain(self.open_to_read(name)?)
    }

    /// Opens a plain file to read and change it. Fails if it has a second name, which can be anywhere.
    pub fn change(&self, name: &OsStr) -> io::Result<File> {
        let file = plain(self.open_to_change(name)?)?;
        self.is_only(&file, name).map(|()| file)
    }
}

fn linked() -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, "a link is in the way")
}

fn plain(file: File) -> io::Result<File> {
    match file.metadata()?.is_file() {
        true => Ok(file),
        false => Err(io::Error::new(ErrorKind::InvalidInput, "not a plain file")),
    }
}

#[cfg(unix)]
mod imp {
    use super::*;
    use std::os::fd::OwnedFd;
    use std::os::unix::ffi::OsStrExt as _;

    use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, RenameFlags};
    use rustix::fs::{fchmod, fstat, linkat, mkdirat, openat, renameat, renameat_with, statat, symlinkat, unlinkat};
    use rustix::io::Errno;

    pub struct SafeDir(OwnedFd);

    /// A folder to go through. Linux does not need the right to list it for that.
    #[cfg(target_os = "linux")]
    const STEP: OFlags = OFlags::PATH.union(OFlags::DIRECTORY).union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);
    #[cfg(not(target_os = "linux"))]
    const STEP: OFlags = OFlags::DIRECTORY.union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);

    impl SafeDir {
        /// Opens the folder at the absolute `path`. Fails if any part of it is a link.
        #[cfg(target_os = "macos")]
        pub fn open(path: &Path) -> io::Result<Self> {
            // Step by step would need the right to list every folder on the way.
            let flags = OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::from_bits_retain(libc::O_NOFOLLOW_ANY as _);
            Ok(Self(rustix::fs::open(path, flags, Mode::empty())?))
        }

        /// Opens the folder at the absolute `path`. Fails if any part of it is a link.
        #[cfg(not(target_os = "macos"))]
        pub fn open(path: &Path) -> io::Result<Self> {
            use std::path::Component;
            let mut dir = Self(rustix::fs::open("/", STEP, Mode::empty())?);
            for part in path.components() {
                dir = match part {
                    Component::RootDir => dir,
                    Component::Normal(name) => dir.child(name)?,
                    _ => return Err(ErrorKind::InvalidInput.into()),
                };
            }
            Ok(dir)
        }

        pub(super) fn again(&self) -> io::Result<Self> {
            Ok(Self(self.0.try_clone()?))
        }

        /// The folder `name` in this one.
        pub fn child(&self, name: impl AsRef<OsStr>) -> io::Result<Self> {
            Ok(Self(openat(&self.0, name.as_ref(), STEP, Mode::empty())?))
        }

        pub(super) fn names(&self) -> io::Result<Vec<OsString>> {
            let mut names = Vec::new();
            // A `PATH` folder cannot be listed itself.
            let list = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
            for entry in Dir::new(openat(&self.0, ".", list, Mode::empty())?)? {
                let name = OsStr::from_bytes(entry?.file_name().to_bytes()).to_owned();
                if name != "." && name != ".." {
                    names.push(name);
                }
            }
            Ok(names)
        }

        pub fn find(&self, name: &OsStr) -> io::Result<Option<Found>> {
            let stat = match statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW) {
                Err(Errno::NOENT) => return Ok(None),
                stat => stat?,
            };
            let kind = match FileType::from_raw_mode(stat.st_mode as _) {
                FileType::Directory => Kind::Folder,
                FileType::RegularFile => Kind::File,
                FileType::Symlink => Kind::Link,
                _ => Kind::Special,
            };
            Ok(Some(Found { kind, size: u64::try_from(stat.st_size).unwrap_or(0) }))
        }

        pub(super) fn open_to_read(&self, name: &OsStr) -> io::Result<File> {
            // Opening a pipe would wait for its other end.
            let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
            Ok(openat(&self.0, name, flags, Mode::empty())?.into())
        }

        pub(super) fn open_to_change(&self, name: &OsStr) -> io::Result<File> {
            let flags = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
            Ok(openat(&self.0, name, flags, Mode::empty())?.into())
        }

        /// Fails unless the open `file` has the name `name` here and no other name anywhere.
        pub fn is_only(&self, file: &File, name: &OsStr) -> io::Result<()> {
            // Both asked through the name: a second one could go between two questions.
            let (named, own) = (statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW)?, fstat(file)?);
            let is_only = named.st_nlink <= 1 && (named.st_dev, named.st_ino) == (own.st_dev, own.st_ino);
            if is_only { Ok(()) } else { Err(linked()) }
        }

        /// Windows needs this before anything is made in the folder.
        pub fn keep(self) -> io::Result<Self> {
            Ok(self)
        }

        pub fn create_new(&self, name: &OsStr) -> io::Result<File> {
            self.create(name, 0o666)
        }

        /// A new file that only the user can read.
        pub fn create_private(&self, name: &OsStr) -> io::Result<File> {
            self.create(name, 0o600)
        }

        /// Gives `file` the rights of the plain file `name`. A file that cannot have them stays as it is.
        pub fn copy_mode(&self, name: &OsStr, file: &File) {
            let Ok(old) = statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW) else { return };
            if FileType::from_raw_mode(old.st_mode as _) == FileType::RegularFile {
                let _ = fchmod(file, Mode::from_raw_mode(old.st_mode as _) & Mode::from_raw_mode(0o777));
            }
        }

        fn create(&self, name: &OsStr, mode: u16) -> io::Result<File> {
            let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            Ok(openat(&self.0, name, flags, Mode::from_raw_mode(mode as _))?.into())
        }

        pub fn create_dir(&self, name: &OsStr) -> io::Result<()> {
            Ok(mkdirat(&self.0, name, Mode::from_raw_mode(0o777))?)
        }

        /// `rename` into another folder.
        pub fn move_into(&self, from: &OsStr, folder: &Self, to: &OsStr) -> io::Result<()> {
            Ok(renameat(&self.0, from, &folder.0, to)?)
        }

        /// `move_into` that replaces nothing: `AlreadyExists` when the name is taken.
        pub fn move_new(&self, from: &OsStr, folder: &Self, to: &OsStr) -> io::Result<()> {
            match renameat_with(&self.0, from, &folder.0, to, RenameFlags::NOREPLACE) {
                // This file system cannot look and rename in one step.
                Err(Errno::INVAL | Errno::NOTSUP | Errno::NOSYS) => match folder.find(to)? {
                    Some(_) => Err(ErrorKind::AlreadyExists.into()),
                    None => self.move_into(from, folder, to),
                },
                done => Ok(done?),
            }
        }

        pub fn remove(&self, name: &OsStr) -> io::Result<()> {
            Ok(unlinkat(&self.0, name, AtFlags::empty())?)
        }

        /// Removes what has the name `name`, a folder with all that is in it. Goes through no link.
        pub fn remove_all(&self, name: &OsStr) -> io::Result<()> {
            if !matches!(self.find(name)?, Some(Found { kind: Kind::Folder, .. })) {
                return self.remove(name);
            }
            let inner = self.child(name)?;
            for name in inner.names()? {
                inner.remove_all(&name)?;
            }
            Ok(unlinkat(&self.0, name, AtFlags::REMOVEDIR)?)
        }

        /// Gives the file `name` the second name `new`.
        pub fn name_again(&self, name: &OsStr, new: &OsStr) -> io::Result<()> {
            Ok(linkat(&self.0, name, &self.0, new, AtFlags::empty())?)
        }

        /// Makes the link `name`.
        pub fn link(&self, target: &OsStr, name: &OsStr) -> io::Result<()> {
            Ok(symlinkat(target, &self.0, name)?)
        }

        /// Copies the plain file `from` of `folder` to the free name `to` here, with its rights and what else
        /// `fs::copy` keeps, which on macOS are its attributes too.
        pub fn copy_file(&self, folder: &Self, from: &OsStr, to: &OsStr) -> io::Result<()> {
            self.fill(&folder.read(from)?, to)
        }

        #[cfg(target_os = "macos")]
        fn fill(&self, source: &File, to: &OsStr) -> io::Result<()> {
            use rustix::fs::{CloneFlags, CopyfileFlags, fclonefileat, fcopyfile};
            use rustix::fs::{copyfile_state_alloc, copyfile_state_free};
            // Without NOFOLLOW it would make the file a link there leads to.
            match fclonefileat(source, &self.0, to, CloneFlags::NOOWNERCOPY | CloneFlags::NOFOLLOW) {
                // Another disk, or one that cannot share content between files.
                Err(Errno::NOTSUP | Errno::XDEV) => {}
                done => return Ok(done?),
            }
            let (file, state) = (self.create_private(to)?, copyfile_state_alloc()?);
            // SAFETY: the state comes from the call above and is freed once, after its last use.
            unsafe {
                let done = fcopyfile(source, &file, state, CopyfileFlags::ALL);
                copyfile_state_free(state)?;
                Ok(done?)
            }
        }

        #[cfg(not(target_os = "macos"))]
        fn fill(&self, mut source: &File, to: &OsStr) -> io::Result<()> {
            let mut file = self.create_private(to)?;
            io::copy(&mut source, &mut file)?;
            Ok(fchmod(&file, Mode::from_raw_mode(fstat(source)?.st_mode as _) & Mode::from_raw_mode(0o777))?)
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::fs::{self, OpenOptions};
    use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::os::windows::io::AsRawHandle as _;
    use std::path::PathBuf;

    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CopyFileW, DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_NAME_NORMALIZED, FILE_SHARE_READ,
        FILE_SHARE_WRITE, FileDispositionInfo, GetFileInformationByHandle, GetFinalPathNameByHandleW, MoveFileExW,
        SetFileInformationByHandle,
    };
    use windows_sys::Win32::Foundation::GENERIC_WRITE;

    pub struct SafeDir {
        path: PathBuf,
        /// Open without the right for others to move or remove the folder.
        held: File,
        /// See `keep`.
        kept: Option<File>,
    }

    /// Where an open file or folder is.
    fn place(file: &File) -> io::Result<PathBuf> {
        let mut path = vec![0u16; 1024];
        loop {
            // SAFETY: an open handle, and a buffer of the given length.
            let size = unsafe {
                GetFinalPathNameByHandleW(file.as_raw_handle(), path.as_mut_ptr(), path.len() as u32, FILE_NAME_NORMALIZED)
            } as usize;
            match size {
                0 => return Err(io::Error::last_os_error()),
                _ if size < path.len() => return Ok(OsString::from_wide(&path[..size]).into()),
                // With the final zero.
                _ => path.resize(size, 0),
            }
        }
    }

    /// Removes the new file itself, wherever it is.
    fn discard(file: &File) {
        let info = FILE_DISPOSITION_INFO { DeleteFile: true as _ };
        // SAFETY: an open handle, and a struct of the size the call expects.
        unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfo,
                (&raw const info).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            );
        }
    }

    /// Fails unless the open `file` is where `path` says and no link led to it. The case may differ: Windows
    /// does not tell names apart by it.
    fn is_at(file: &File, path: &Path) -> io::Result<()> {
        let real = place(file)?;
        let low = |path: &Path| {
            let text = path.to_string_lossy().to_lowercase().replace('/', "\\");
            // `dunce` leaves that start on a long path.
            match text.strip_prefix(r"\\?\unc\") {
                Some(rest) => format!(r"\\{rest}"),
                None => text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned(),
            }
        };
        if low(&real) == low(path) { Ok(()) } else { Err(linked()) }
    }

    fn hold(path: &Path, flags: u32, can_write: bool) -> io::Result<File> {
        OpenOptions::new()
            .read(true)
            .write(can_write)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(flags | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
    }

    impl SafeDir {
        /// Opens the folder at the absolute `path`. Fails if any part of it is a link.
        pub fn open(path: &Path) -> io::Result<Self> {
            let held = hold(path, FILE_FLAG_BACKUP_SEMANTICS, false)?;
            if !held.metadata()?.file_type().is_dir() {
                return Err(ErrorKind::NotADirectory.into());
            }
            // After it is held, so that the answer stays true.
            is_at(&held, path)?;
            Ok(Self { path: path.to_owned(), held, kept: None })
        }

        /// An empty folder can become a link while it is held, but not with a file in it that nobody else can
        /// remove. Call before anything is made in the folder. The file goes when the folder is closed.
        pub fn keep(mut self) -> io::Result<Self> {
            let path = self.path.join(format!(".cozzle-hold-{}", crate::ipc::token()));
            let mut new = OpenOptions::new();
            new.write(true).create_new(true).access_mode(GENERIC_WRITE | DELETE);
            let kept = new.share_mode(0).custom_flags(FILE_FLAG_DELETE_ON_CLOSE).open(&path)?;
            is_at(&kept, &path)?;
            self.kept = Some(kept);
            Ok(self)
        }

        /// How many names (hard links) the open file has.
        pub fn count_names(file: &File) -> Option<u64> {
            // SAFETY: an all-zero struct is valid, and the handle is open for the call.
            let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
            let is_read = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } != 0;
            is_read.then(|| info.nNumberOfLinks.into())
        }

        /// Fails unless the open `file` has the name `name` here and no other name anywhere.
        pub fn is_only(&self, file: &File, name: &OsStr) -> io::Result<()> {
            is_at(file, &self.path.join(name))?;
            if Self::count_names(file).is_some_and(|n| n <= 1) { Ok(()) } else { Err(linked()) }
        }

        pub(super) fn again(&self) -> io::Result<Self> {
            Self::open(&self.path)
        }

        pub fn child(&self, name: impl AsRef<OsStr>) -> io::Result<Self> {
            Self::open(&self.path.join(name.as_ref()))
        }

        pub(super) fn names(&self) -> io::Result<Vec<OsString>> {
            fs::read_dir(&self.path)?.map(|entry| Ok(entry?.file_name())).collect()
        }

        pub fn find(&self, name: &OsStr) -> io::Result<Option<Found>> {
            let meta = match fs::symlink_metadata(self.path.join(name)) {
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
                meta => meta?,
            };
            let kind = match meta.file_type() {
                file if file.is_symlink() => Kind::Link,
                file if file.is_dir() => Kind::Folder,
                file if file.is_file() => Kind::File,
                _ => Kind::Special,
            };
            Ok(Some(Found { kind, size: meta.len() }))
        }

        pub(super) fn open_to_read(&self, name: &OsStr) -> io::Result<File> {
            self.open_file(name, false)
        }

        pub(super) fn open_to_change(&self, name: &OsStr) -> io::Result<File> {
            self.open_file(name, true)
        }

        fn open_file(&self, name: &OsStr, can_write: bool) -> io::Result<File> {
            let path = self.path.join(name);
            let file = hold(&path, 0, can_write)?;
            is_at(&file, &path)?;
            Ok(file)
        }

        pub fn create_new(&self, name: &OsStr) -> io::Result<File> {
            let path = self.path.join(name);
            let access = GENERIC_WRITE | DELETE;
            let file = OpenOptions::new().write(true).create_new(true).access_mode(access).open(&path)?;
            // An empty folder can be turned into a link while it is held, but not one with a file in it.
            if let Err(e) = is_at(&file, &path) {
                discard(&file);
                return Err(e);
            }
            Ok(file)
        }

        pub fn create_dir(&self, name: &OsStr) -> io::Result<()> {
            fs::create_dir(self.path.join(name))?;
            self.child(name).map(drop)
        }

        /// A new file gets the rights of its folder on Windows.
        pub fn create_private(&self, name: &OsStr) -> io::Result<File> {
            self.create_new(name)
        }

        pub fn copy_mode(&self, _name: &OsStr, _file: &File) {}

        /// `rename` into another folder.
        pub fn move_into(&self, from: &OsStr, folder: &Self, to: &OsStr) -> io::Result<()> {
            fs::rename(self.path.join(from), folder.path.join(to))
        }

        /// `move_into` that replaces nothing: `AlreadyExists` when the name is taken.
        pub fn move_new(&self, from: &OsStr, folder: &Self, to: &OsStr) -> io::Result<()> {
            let (from, to) = (self.wide(from)?, folder.wide(to)?);
            // SAFETY: both paths end in a zero and live for the call.
            match unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } {
                0 => Err(io::Error::last_os_error()),
                _ => Ok(()),
            }
        }

        /// The path of `name` here for a call of the system, in the form that may be of any length. That form takes
        /// a name as it is, so dots and spaces at its end go first, as Windows drops them elsewhere.
        fn wide(&self, name: &OsStr) -> io::Result<Vec<u16>> {
            let path = std::path::absolute(self.path.join(name))?;
            let path = place(&self.held)?.join(path.file_name().ok_or(ErrorKind::InvalidInput)?);
            Ok(path.as_os_str().encode_wide().chain([0]).collect())
        }

        pub fn remove(&self, name: &OsStr) -> io::Result<()> {
            fs::remove_file(self.path.join(name))
        }

        /// Removes what has the name `name`, a folder with all that is in it. Goes through no link.
        pub fn remove_all(&self, name: &OsStr) -> io::Result<()> {
            let path = self.path.join(name);
            fs::remove_file(&path).or_else(|_| fs::remove_dir_all(&path))
        }

        /// Gives the file `name` the second name `new`.
        pub fn name_again(&self, name: &OsStr, new: &OsStr) -> io::Result<()> {
            fs::hard_link(self.path.join(name), self.path.join(new))
        }

        /// A link cannot be made again as it is here, so it is left out.
        pub fn link(&self, _target: &OsStr, _name: &OsStr) -> io::Result<()> {
            Ok(())
        }

        /// Copies the plain file `from` of `folder` to the free name `to` here, with what else `fs::copy` keeps. The
        /// system's copy takes paths, so what they lead through stays open: `keep` this folder. It would also make
        /// the file a link with that name leads to, so the copy first gets a name nobody can know.
        pub fn copy_file(&self, folder: &Self, from: &OsStr, to: &OsStr) -> io::Result<()> {
            debug_assert!(self.kept.is_some(), "the folder can become a link");
            let _source = folder.read(from)?;
            let temp = OsString::from(format!(".cozzle-copy-{}", crate::ipc::token()));
            let (source, copy) = (folder.wide(from)?, self.wide(&temp)?);
            // SAFETY: both paths end in a zero and live for the call.
            if unsafe { CopyFileW(source.as_ptr(), copy.as_ptr(), 1) } == 0 {
                return Err(io::Error::last_os_error());
            }
            self.move_new(&temp, self, to).inspect_err(|_| {
                self.remove(&temp).ok();
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    struct Place(PathBuf);

    impl Place {
        /// `work/sub/a` and `secret/a`.
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("cozzle-safe-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("work/sub")).unwrap();
            fs::create_dir_all(dir.join("secret")).unwrap();
            fs::write(dir.join("work/sub/a"), "mine").unwrap();
            fs::write(dir.join("secret/a"), "secret").unwrap();
            Self(dunce::canonicalize(dir).unwrap())
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A link to a folder that needs no special right: a symbolic link, or a junction on Windows.
    fn link(to: &Path, at: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(to, at).unwrap();
        #[cfg(windows)]
        {
            let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(at).arg(to).output().unwrap();
            assert!(made.status.success(), "{made:?}");
        }
    }

    #[test]
    fn works_in_the_folder_it_opened() {
        let place = Place::new("plain");
        let work = SafeDir::open(&place.0.join("work")).unwrap();
        let sub = work.folder("sub").unwrap();
        assert_eq!(io::read_to_string(sub.read("a".as_ref()).unwrap()).unwrap(), "mine");
        assert!(sub.create_new("a".as_ref()).is_err() && sub.find("none".as_ref()).unwrap().is_none());
        drop(sub.create_new("b".as_ref()).unwrap());
        sub.rename("b".as_ref(), "a".as_ref()).unwrap();
        assert_eq!(fs::read_to_string(place.0.join("work/sub/a")).unwrap(), "");
        sub.create_dir("c".as_ref()).unwrap();
        // A name that is taken stays what it was.
        fs::write(place.0.join("work/new"), "new").unwrap();
        for taken in ["a", "c"] {
            let refused = work.move_new("new".as_ref(), &sub, taken.as_ref()).unwrap_err();
            assert_eq!(refused.kind(), ErrorKind::AlreadyExists, "{taken}");
        }
        assert_eq!(fs::read_to_string(place.0.join("work/sub/a")).unwrap(), "");
        work.move_new("new".as_ref(), &sub, "d".as_ref()).unwrap();
        assert_eq!(fs::read_to_string(place.0.join("work/sub/d")).unwrap(), "new");
        sub.remove("d".as_ref()).unwrap();
        sub.remove("a".as_ref()).unwrap();
        let all = sub.entries().unwrap();
        assert!(all.len() == 1 && all[0].0 == "c" && all[0].1.kind == Kind::Folder);
        assert!(work.read("sub".as_ref()).is_err(), "a folder is not read");
    }

    #[test]
    fn a_link_is_not_followed_at_any_step() {
        let place = Place::new("links");
        let (work, secret) = (place.0.join("work"), place.0.join("secret"));
        link(&secret, &work.join("out"));
        link(&work, &place.0.join("again"));
        assert!(SafeDir::open(&work.join("out")).is_err());
        assert!(SafeDir::open(&place.0.join("again/sub")).is_err());
        let work = SafeDir::open(&work).unwrap();
        assert!(work.folder("out").is_err());
        assert!(matches!(work.find("out".as_ref()).unwrap(), Some(Found { kind: Kind::Link, .. })));
    }

    /// A program swaps the folder for a link after it was opened.
    #[test]
    fn a_folder_swapped_for_a_link_gives_nothing_away() {
        let place = Place::new("swap");
        let (sub, secret) = (place.0.join("work/sub"), place.0.join("secret"));
        let open = SafeDir::open(&sub).unwrap();
        let is_moved = fs::rename(&sub, place.0.join("work/old")).is_ok();
        assert_eq!(is_moved, cfg!(unix), "Windows keeps it in place");
        if is_moved {
            link(&secret, &sub);
        }
        assert_eq!(io::read_to_string(open.read("a".as_ref()).unwrap()).unwrap(), "mine");
        drop(open.create_new("new".as_ref()).unwrap());
        assert!(!secret.join("new").exists());
    }

    #[test]
    fn a_file_with_a_name_elsewhere_is_not_opened_to_change() {
        let place = Place::new("change");
        let (sub, secret) = (place.0.join("work/sub"), place.0.join("secret/a"));
        fs::hard_link(&secret, sub.join("second")).unwrap();
        let dir = SafeDir::open(&sub).unwrap();
        let file = dir.change("a".as_ref()).unwrap();
        assert!(dir.change("second".as_ref()).is_err() && dir.is_only(&file, "second".as_ref()).is_err());
        #[cfg(unix)]
        {
            link(&secret, &sub.join("link"));
            assert!(dir.change("link".as_ref()).is_err());
            fs::rename(sub.join("link"), sub.join("a")).unwrap();
            assert!(dir.is_only(&file, "a".as_ref()).is_err(), "it has lost its name to a link");
        }
    }

    #[test]
    fn a_copy_makes_no_file_a_link_leads_to() {
        let place = Place::new("nowhere");
        let (sub, none) = (place.0.join("work").join("sub"), place.0.join("secret").join("none"));
        let dir = SafeDir::open(&sub).and_then(SafeDir::keep).unwrap();
        link(&none, &sub.join("folder"));
        let is_refused = dir.create_dir("folder".as_ref()).is_err();
        assert!(!none.exists() && is_refused, "a folder");
        #[cfg(unix)]
        link(&none, &sub.join("new"));
        #[cfg(windows)]
        if let Err(e) = std::os::windows::fs::symlink_file(&none, sub.join("new")) {
            assert!(std::env::var_os("CI").is_none(), "{e}");
            // It takes a right that not every user has.
            return;
        }
        let is_refused = dir.copy_file(&dir, "a".as_ref(), "new".as_ref()).is_err();
        assert!(!none.exists() && is_refused, "a file");
        dir.copy_file(&dir, "a".as_ref(), "copy".as_ref()).unwrap();
        assert_eq!(fs::read_to_string(sub.join("copy")).unwrap(), "mine");
    }

    /// Turns the empty folder `at` into a junction, as another program can while it is open here.
    #[cfg(windows)]
    fn turn_into_link(at: &Path, to: &Path) -> bool {
        use std::os::windows::{ffi::OsStrExt as _, fs::OpenOptionsExt as _, io::AsRawHandle as _};
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT};
        const FSCTL_SET_REPARSE_POINT: u32 = 0x000900a4;
        let to: Vec<u16> = OsStr::new(r"\??\").encode_wide().chain(to.as_os_str().encode_wide()).collect();
        let size = (to.len() * 2) as u16;
        // IO_REPARSE_TAG_MOUNT_POINT, the length of the rest, and where the two names are, the second one empty.
        let head = [0x0003, 0xa000, size + 12, 0, 0, size, size + 2, 0];
        let data: Vec<u16> = head.into_iter().chain(to).chain([0, 0]).collect();
        let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
        let dir = fs::OpenOptions::new().write(true).custom_flags(flags).open(at).unwrap();
        let (from, length, mut got) = (data.as_ptr().cast(), (data.len() * 2) as u32, 0);
        let none = std::ptr::null_mut();
        // SAFETY: an open handle and a buffer of the given length; nothing is written back.
        unsafe {
            windows_sys::Win32::System::IO::DeviceIoControl(
                dir.as_raw_handle(), FSCTL_SET_REPARSE_POINT, from, length, none, 0, &mut got, std::ptr::null_mut(),
            ) != 0
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_kept_folder_cannot_become_a_link() {
        let place = Place::new("kept");
        let (work, secret) = (SafeDir::open(&place.0.join("work")).unwrap(), place.0.join("secret"));
        let empty = place.0.join("work/empty");
        fs::create_dir(&empty).unwrap();
        let kept = work.child("empty").and_then(SafeDir::keep).unwrap();
        assert!(!turn_into_link(&empty, &secret));
        drop(kept);
        assert_eq!(fs::read_dir(&empty).unwrap().count(), 0, "nothing is left");
        let held = work.child("empty").unwrap();
        assert!(turn_into_link(&empty, &secret), "holding it is not enough");
        assert!(held.create_new("new".as_ref()).is_err() && held.keep().is_err());
        work.remove_all("empty".as_ref()).unwrap();
        assert!(!empty.exists());
        assert_eq!(fs::read_dir(&secret).unwrap().count(), 1, "as it was");
        assert_eq!(fs::read_to_string(secret.join("a")).unwrap(), "secret");
    }

    /// Windows gives long paths another form.
    #[test]
    fn a_long_path_is_no_link() {
        let place = Place::new("long");
        let (deep, name) = (place.0.join("work/func").join("d".repeat(120)).join("e".repeat(120)), "f".repeat(60));
        fs::create_dir_all(&deep).unwrap();
        let dir = SafeDir::open(&deep).and_then(SafeDir::keep).unwrap();
        drop(dir.create_new(name.as_ref()).unwrap());
        assert!(dir.read(name.as_ref()).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_file_or_pipe_is_not_read() {
        let place = Place::new("files");
        let work = place.0.join("work");
        link(&place.0.join("secret/a"), &work.join("a"));
        let pipe = std::ffi::CString::new(work.join("pipe").to_str().unwrap()).unwrap();
        // SAFETY: a valid C string.
        assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
        let work = SafeDir::open(&work).unwrap();
        assert!(work.read("a".as_ref()).is_err() && work.read("pipe".as_ref()).is_err());
        assert!(work.create_new("a".as_ref()).is_err());
    }
}
