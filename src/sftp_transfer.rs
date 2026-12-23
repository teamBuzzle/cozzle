//! Copies files and folders between this computer and a server over one SFTP connection.
//!
//! A file goes piece by piece under a temporary name next to its place and is renamed at the end, so a
//! transfer that breaks off never harms what was there. Names that a server or a folder gives are refused
//! when they could lead anywhere else (`name_ok`), and links inside a folder are skipped, not followed.
//! Files here are reached from an open folder (`SafeDir`), so a link that a program puts in the way during
//! the copy leads nowhere. A server has no such calls: there only what is at each name is looked at first.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::safe_dir::SafeDir;
use crate::sftp::{Attrs, Entry, Error, Kind, Sftp};

/// Files and folders one transfer takes at most.
const MAX_ITEMS: usize = 100_000;
const MAX_DEPTH: usize = 100;
const MAX_NAME: usize = 255;

/// What to do about a file that is there already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clash {
    /// Let the user say it each time.
    Ask,
    Replace,
    KeepBoth,
    Skip,
    /// Change nothing.
    Fail,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Way {
    /// `name` in the server's folder `dir` goes into the local folder `to`.
    Down { dir: String, name: String, to: PathBuf },
    /// `from` goes into the server's folder `to`.
    Up { from: PathBuf, to: String },
}

impl Way {
    /// What the user chose, for a row or a message. Not a safe name yet.
    pub fn name(&self) -> String {
        match self {
            Way::Down { name, .. } => name.clone(),
            Way::Up { from, .. } => from.file_name().unwrap_or(from.as_os_str()).to_string_lossy().into_owned(),
        }
    }
}

/// Who started a transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// The user, who chose the files in the window. A link they chose stands for its file.
    User,
    /// A `cozzle` command. Its paths are those the user read on the card, so a link in them is an error.
    /// It gets nothing from Git's own folders and puts nothing there, since their hooks run.
    Command,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progress {
    pub bytes: u64,
    pub total: u64,
    pub files: u64,
    pub of: u64,
}

/// Why something was left out.
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    Name,
    Link,
    /// A pipe or device.
    Special,
    Exists,
    Deep,
    Failed(Error),
}

#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub files: u64,
    pub bytes: u64,
    pub skipped: Vec<(String, Why)>,
    /// The name the file or folder got.
    pub name: String,
}

/// Follows a transfer. Both calls may use the connection.
pub trait Watch<R, W> {
    /// Called between two pieces. False stops the transfer.
    fn go_on(&mut self, sftp: &mut Sftp<R, W>, progress: &Progress) -> bool;
    /// `name` is there already. None stops the transfer.
    fn clash(&mut self, sftp: &mut Sftp<R, W>, name: &str) -> Option<Clash>;
}

/// Whether a name is one plain file name on every system. A name from a server is not trusted.
pub fn name_ok(name: &str) -> bool {
    is_plain(name, cfg!(windows))
}

fn is_plain(name: &str, on_windows: bool) -> bool {
    let is_bad = |c: char| {
        c.is_control()
            // U+FFFD stands for bytes that were not text.
            || matches!(c, '/' | '\\' | '\u{FFFD}')
            // They reorder the text around them, so `exe.txt` could be shown for `txt.exe`.
            || matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
            || on_windows && matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*')
    };
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let port = stem.strip_prefix("COM").or(stem.strip_prefix("LPT"));
    let is_device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || port.is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"));
    let is_cut = on_windows && name.ends_with(['.', ' ']);
    !matches!(name, "" | "." | "..") && name.len() <= MAX_NAME && !name.contains(is_bad) && !is_device && !is_cut
}

/// Whether some system opens Git's own folder by this name.
pub fn is_git(name: &str) -> bool {
    // macOS leaves these out of names.
    let is_unseen = |c: char| matches!(c, '\u{200C}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{206A}'..='\u{206F}' | '\u{FEFF}');
    let name: String = name.chars().filter(|c| !is_unseen(*c)).collect();
    // Windows: what follows a colon names a part of the same file or folder.
    let name = name.split(':').next().unwrap_or_default().trim_end_matches(['.', ' ']).to_lowercase();
    let is_short = name.strip_prefix("git~").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    name == ".git" || is_short
}

/// Whether a path on a server leads into Git's own folder.
pub fn in_git(path: &str) -> bool {
    path.split(['/', '\\']).any(is_git)
}

/// `name` in the server's folder `dir`.
pub fn join(dir: &str, name: &str) -> String {
    format!("{}/{name}", dir.trim_end_matches('/'))
}

/// `a (2).txt` for `a.txt`.
fn numbered(name: &str, n: usize) -> String {
    match name.rfind('.').filter(|at| *at > 0) {
        Some(at) => format!("{} ({n}){}", &name[..at], &name[at..]),
        None => format!("{name} ({n})"),
    }
}

/// One file or folder to copy.
struct Item {
    /// From the folder that holds what the user chose, with `/` between checked names.
    rel: String,
    is_folder: bool,
    size: u64,
}

struct Copy<'a, R, W> {
    sftp: &'a mut Sftp<R, W>,
    watch: &'a mut dyn Watch<R, W>,
    way: &'a Way,
    by: By,
    /// The folder here that files come from or go to.
    here: SafeDir,
    /// The real name in `here` of what is uploaded: another than the one it gets if the user chose a link.
    source: OsString,
    clash: Clash,
    /// The file on the server that is not complete yet.
    temp: &'a mut Option<String>,
    progress: Progress,
    report: Report,
}

/// Copies what `way` says. `temp` names the unfinished file on the server while there is one; it still does
/// after the connection was lost, for the caller to remove later.
pub fn run<R: Read, W: Write>(
    sftp: &mut Sftp<R, W>,
    way: &Way,
    by: By,
    clash: Clash,
    watch: &mut dyn Watch<R, W>,
    temp: &mut Option<String>,
) -> Result<Report, Error> {
    let mut way = way.clone();
    if by == By::Command {
        let far = match &mut way {
            Way::Down { dir, .. } => dir,
            Way::Up { to, .. } => to,
        };
        // Every link in it resolved. The copy uses that path, so a link changed since leads nowhere else.
        let real = sftp.realpath(far)?;
        if in_git(far) || in_git(&real) {
            return Err(Error::Local(format!("{far} is in Git's own folder")));
        }
        *far = real;
    }
    let (here, source) = open_here(&way, by).map_err(local)?;
    let mut copy = Copy { sftp, watch, way: &way, by, here, source, clash, temp, progress: Progress::default(), report: Report::default() };
    copy.run()?;
    Ok(copy.report)
}

fn local(e: std::io::Error) -> Error {
    Error::Local(e.to_string())
}

/// The folder here that `way` uses, and the name in it of what is uploaded.
fn open_here(way: &Way, by: By) -> std::io::Result<(SafeDir, OsString)> {
    // The user means what their folders lead to now.
    let real = |path: &Path| if by == By::User { dunce::canonicalize(path) } else { Ok(path.to_owned()) };
    let split = |path: &Path| Some((path.parent()?.to_owned(), path.file_name()?.to_owned()));
    let none = || std::io::Error::from(std::io::ErrorKind::InvalidInput);
    match way {
        Way::Down { to, .. } => Ok((SafeDir::open(&real(to)?)?, OsString::new())),
        Way::Up { from, .. } => {
            let chosen = real(from)?;
            // A link to a folder is not followed, only one to a file.
            let (folder, name) = match split(&chosen).filter(|_| chosen.is_file()) {
                Some(file) => file,
                None => split(from).ok_or_else(none)?,
            };
            Ok((SafeDir::open(&real(&folder)?)?, name))
        }
    }
}

/// The folder and the name of `rel`.
fn split(rel: &str) -> (&str, &str) {
    rel.rsplit_once('/').unwrap_or(("", rel))
}

impl<R: Read, W: Write> Copy<'_, R, W> {
    fn run(&mut self) -> Result<(), Error> {
        let items = match self.way {
            Way::Down { dir, name, .. } => self.look_on_server(dir, name)?,
            Way::Up { .. } => self.look_here()?,
        };
        let Some(top) = items.first().map(|i| i.rel.clone()) else { return Ok(()) };
        let is_there = self.find(&top)?.is_some();
        if is_there && self.clash == Clash::Fail {
            return Err(Error::Exists(top));
        }
        // Files in a folder go into the one that is there, unless both are to be kept.
        let is_single = !items[0].is_folder;
        let keeps_both = is_there && !is_single && self.clash == Clash::KeepBoth;
        let new_top = if keeps_both { self.free_name(&top)? } else { top.clone() };
        self.report.name.clone_from(&new_top);
        self.progress.of = items.iter().filter(|i| !i.is_folder).count() as u64;
        self.progress.total = items.iter().fold(0, |sum, i| sum.saturating_add(i.size));
        // Folders that could not be made. Everything below them is left out too.
        let mut blocked = HashSet::new();
        for item in &items {
            if !self.watch.go_on(self.sftp, &self.progress) {
                return Err(Error::Cancelled);
            }
            let target = format!("{new_top}{}", &item.rel[top.len()..]);
            if target.rsplit_once('/').is_some_and(|(parent, _)| blocked.contains(parent)) {
                blocked.extend(item.is_folder.then_some(target));
                continue;
            }
            let done = if item.is_folder { self.folder(&target) } else { self.file(item, &target) };
            match done {
                Ok(true) => {}
                Ok(false) => {
                    self.skip(&target, Why::Exists);
                    blocked.extend(item.is_folder.then_some(target));
                }
                Err(e @ (Error::Lost(_) | Error::Cancelled)) => return Err(e),
                Err(e) if is_single => return Err(e),
                Err(e) => {
                    self.skip(&target, Why::Failed(e));
                    blocked.extend(item.is_folder.then_some(target));
                }
            }
        }
        Ok(())
    }

    fn takes(&self, name: &str) -> bool {
        name_ok(name) && !(self.by == By::Command && is_git(name))
    }

    fn skip(&mut self, name: &str, why: Why) {
        self.report.skipped.push((name.to_owned(), why));
    }

    /// Everything to copy from the server. What cannot be copied goes to the report.
    fn look_on_server(&mut self, dir: &str, name: &str) -> Result<Vec<Item>, Error> {
        if !self.takes(name) {
            self.skip(name, Why::Name);
            return Ok(Vec::new());
        }
        let path = join(dir, name);
        let mut attrs = self.sftp.lstat(&path)?;
        let is_link = attrs.kind() == Kind::Link;
        if is_link && self.by == By::User {
            // The user chose this link itself, so the file it leads to is meant.
            attrs = self.sftp.stat(&path)?;
        }
        self.look(name, attrs.kind(), attrs.size, is_link, |this, rel| {
            let list = this.sftp.list(&join(dir, rel))?;
            Ok(list.into_iter().map(|Entry { name, kind, attrs }| (Some(name), kind, attrs.size)).collect())
        })
    }

    /// Everything to copy from this computer.
    fn look_here(&mut self) -> Result<Vec<Item>, Error> {
        let name = self.way.name();
        if !self.takes(&name) {
            self.skip(&name, Why::Name);
            return Ok(Vec::new());
        }
        let found = self.here.find(&self.source).map_err(local)?.ok_or(Error::NotFound)?;
        self.look(&name, found.kind, Some(found.size), false, |this, rel| {
            let all = this.here.folder(rel).and_then(|dir| dir.entries()).map_err(local)?;
            Ok(all.into_iter().map(|(name, found)| (name.into_string().ok(), found.kind, Some(found.size))).collect())
        })
    }

    /// The chosen file or folder `name` and, with `list`, what is in it. `list` gives the names, kinds and
    /// sizes in a folder; a name that is not text is None.
    fn look(
        &mut self,
        name: &str,
        kind: Kind,
        size: Option<u64>,
        is_link: bool,
        list: impl Fn(&mut Self, &str) -> Result<Vec<(Option<String>, Kind, Option<u64>)>, Error>,
    ) -> Result<Vec<Item>, Error> {
        let mut items = Vec::new();
        match kind {
            Kind::File => items.push(Item { rel: name.to_owned(), is_folder: false, size: size.unwrap_or(0) }),
            Kind::Folder if !is_link => {}
            Kind::Folder | Kind::Link => self.skip(name, Why::Link),
            Kind::Special => self.skip(name, Why::Special),
        }
        if kind != Kind::Folder || is_link {
            return Ok(items);
        }
        items.push(Item { rel: name.to_owned(), is_folder: true, size: 0 });
        let mut open = vec![(name.to_owned(), 1)];
        while let Some((folder, depth)) = open.pop() {
            if !self.watch.go_on(self.sftp, &self.progress) {
                return Err(Error::Cancelled);
            }
            let names = match list(self, &folder) {
                Ok(names) => names,
                Err(e) if depth == 1 || matches!(e, Error::Lost(_)) => return Err(e),
                Err(e) => {
                    self.skip(&folder, Why::Failed(e));
                    continue;
                }
            };
            for (name, kind, size) in names {
                let shown = name.as_deref().unwrap_or("\u{FFFD}");
                let rel = format!("{folder}/{shown}");
                match kind {
                    _ if !self.takes(shown) => self.skip(&rel, Why::Name),
                    Kind::Link => self.skip(&rel, Why::Link),
                    Kind::Special => self.skip(&rel, Why::Special),
                    Kind::Folder if depth >= MAX_DEPTH => self.skip(&rel, Why::Deep),
                    Kind::Folder => {
                        open.push((rel.clone(), depth + 1));
                        items.push(Item { rel, is_folder: true, size: 0 });
                    }
                    Kind::File => items.push(Item { rel, is_folder: false, size: size.unwrap_or(0) }),
                }
            }
            if items.len() + self.report.skipped.len() > MAX_ITEMS {
                return Err(Error::TooMany);
            }
        }
        Ok(items)
    }

    /// What is at `rel` in the target folder: its kind and, on a server, its attributes.
    fn find(&mut self, rel: &str) -> Result<Option<(Kind, Attrs)>, Error> {
        match self.way {
            Way::Down { .. } => {
                let (folder, name) = split(rel);
                let found = self.here.folder(folder).and_then(|dir| dir.find(name.as_ref())).map_err(local)?;
                Ok(found.map(|found| (found.kind, Attrs::default())))
            }
            Way::Up { to, .. } => match self.sftp.lstat(&join(to, rel)) {
                Ok(attrs) => Ok(Some((attrs.kind(), attrs))),
                Err(Error::NotFound) => Ok(None),
                Err(e) => Err(e),
            },
        }
    }

    /// `rel` with a number that makes it free.
    fn free_name(&mut self, rel: &str) -> Result<String, Error> {
        let (folder, name) = split(rel);
        for n in 2..1000 {
            let name = numbered(name, n);
            let rel = if folder.is_empty() { name } else { format!("{folder}/{name}") };
            if self.find(&rel)?.is_none() {
                return Ok(rel);
            }
        }
        Err(Error::Exists(rel.to_owned()))
    }

    /// Makes sure that the folder `rel` is there. False if something else has its name, also a link: what
    /// it leads to is not the folder the user chose.
    fn folder(&mut self, rel: &str) -> Result<bool, Error> {
        match (self.find(rel)?, self.way) {
            (Some((kind, _)), _) => Ok(kind == Kind::Folder),
            (None, Way::Down { .. }) => {
                let (folder, name) = split(rel);
                let folder = self.here.folder(folder).and_then(SafeDir::keep);
                folder.and_then(|dir| dir.create_dir(name.as_ref())).map(|()| true).map_err(local)
            }
            (None, Way::Up { to, .. }) => self.sftp.mkdir(&join(to, rel)).map(|()| true),
        }
    }

    /// Copies one file to `rel`. False if it was left out because of what is there.
    fn file(&mut self, item: &Item, rel: &str) -> Result<bool, Error> {
        let mut rel = rel.to_owned();
        let mut replaces = None;
        if let Some((kind, attrs)) = self.find(&rel)? {
            let clash = match self.clash {
                Clash::Ask => self.watch.clash(self.sftp, &rel).ok_or(Error::Cancelled)?,
                clash => clash,
            };
            match clash {
                Clash::Replace if kind != Kind::Folder => replaces = Some(attrs),
                Clash::KeepBoth => rel = self.free_name(&rel)?,
                Clash::Fail => return Err(Error::Exists(rel)),
                Clash::Replace | Clash::Skip | Clash::Ask => return Ok(false),
            }
        }
        let before = self.progress.bytes;
        let bytes = match self.way {
            Way::Down { dir, .. } => self.download(&join(dir, &item.rel), item.size, &rel, replaces.is_some())?,
            Way::Up { to, .. } => self.upload(&item.rel, &join(to, &rel), replaces)?,
        };
        if !rel.contains('/') {
            self.report.name = rel;
        }
        self.report.files += 1;
        self.report.bytes += bytes;
        self.progress.files += 1;
        self.progress.bytes = before + bytes;
        Ok(true)
    }

    fn download(&mut self, path: &str, size: u64, target: &str, replaces: bool) -> Result<u64, Error> {
        let (folder, name) = split(target);
        let folder = self.here.folder(folder).and_then(SafeDir::keep).map_err(local)?;
        let name = OsStr::new(name);
        let temp = Temp(&folder, temp_name().into());
        let mut out = folder.create_private(&temp.1).map_err(local)?;
        let Self { sftp, watch, progress, .. } = self;
        let before = progress.bytes;
        let done = sftp.download(path, size, &mut out, &mut |sftp, done| {
            progress.bytes = before + done;
            watch.go_on(sftp, progress)
        })?;
        // The old file goes only once the new one is safely on the disk.
        out.sync_all().map_err(local)?;
        if !replaces {
            // Takes the name, or fails if it was taken since: a rename would replace that file.
            folder.create_new(name).map_err(local)?;
        }
        folder.copy_mode(name, &out);
        drop(out);
        if let Err(e) = folder.rename(&temp.1, name) {
            if !replaces {
                let _ = folder.remove(name);
            }
            return Err(local(e));
        }
        Ok(done)
    }

    fn upload(&mut self, from: &str, target: &str, replaces: Option<Attrs>) -> Result<u64, Error> {
        let (folder, name) = split(from);
        // Only the file the user chose itself can have another name here.
        let name = if folder.is_empty() { &self.source } else { OsStr::new(name) };
        let mut file = self.here.folder(folder).and_then(|dir| dir.read(name)).map_err(local)?;
        let folder = target.rsplit_once('/').map_or("", |(folder, _)| folder);
        let temp = join(folder, &temp_name());
        *self.temp = Some(temp.clone());
        let Self { sftp, watch, progress, .. } = self;
        let before = progress.bytes;
        let mode = replaces.filter(|a| a.kind() == Kind::File).and_then(|a| a.mode);
        let sent = sftp.upload(&mut file, &temp, mode, &mut |sftp, done| {
            progress.bytes = before + done;
            watch.go_on(sftp, progress)
        });
        let done = sent.and_then(|bytes| {
            match replaces {
                Some(_) => sftp.replace(&temp, target)?,
                None => sftp.rename(&temp, target)?,
            }
            Ok(bytes)
        });
        if matches!(done, Err(Error::Lost(_))) {
            return done;
        }
        if done.is_err() {
            sftp.remove(&temp).ok();
        }
        *self.temp = None;
        done
    }
}

fn temp_name() -> String {
    format!(".cozzle-{}.part", &crate::ipc::token()[..16])
}

/// A file that goes unless it was renamed.
struct Temp<'a>(&'a SafeDir, OsString);

impl Drop for Temp<'_> {
    fn drop(&mut self) {
        let _ = self.0.remove(&self.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_names_pass() {
        for name in ["a", ".bashrc", "한글 이름.txt", "a b'\"", "console", "com10", "auxiliary.c", "👨‍👩‍👧"] {
            assert!(is_plain(name, false), "{name}");
        }
        let long = "x".repeat(256);
        let bad = [
            "", ".", "..", "a/b", "/etc", "..\\x", "a\\b", "a\0b", "a\nb", "\u{1b}[2J", "a\u{202e}txt.exe", "\u{FFFD}",
            "CON", "con", "nul.txt", "Com1", "LPT9.log", "aux .c", "COM¹", &long,
        ];
        for name in bad {
            assert!(!is_plain(name, false), "{name:?}");
        }
        // Ordinary elsewhere.
        for name in ["12:30.log", "a.", "a ", "what?", "a|b", "a*", "x:stream"] {
            assert!(is_plain(name, false) && !is_plain(name, true), "{name}");
        }
    }

    #[test]
    fn git_folders_are_known_by_every_name() {
        for name in [".git", ".GIT", ".git.", ".git ", ".git. .", "git~1", "GIT~12", ".git::$INDEX_ALLOCATION", ".g\u{200c}it"] {
            assert!(is_git(name), "{name:?}");
        }
        for name in [".github", ".gitignore", "git", "git~", "git~x", "a.git", ""] {
            assert!(!is_git(name), "{name:?}");
        }
        assert!(in_git("/srv/app/.Git/hooks") && in_git("C:\\app\\GIT~1") && !in_git("/srv/git/app.git"));
    }

    #[test]
    fn a_kept_file_gets_a_number_before_its_ending() {
        assert_eq!(numbered("a.txt", 2), "a (2).txt");
        assert_eq!(numbered(".bashrc", 3), ".bashrc (3)");
        assert_eq!(numbered("Makefile", 2), "Makefile (2)");
        assert_eq!((join("/", "a"), join("/b", "a")), ("/a".into(), "/b/a".into()));
    }
}

#[cfg(all(test, unix))]
mod server_tests {
    use std::fs::{self, File};
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::sftp::test_server::{Client, Server, start};

    /// Answers clashes from a list, and stops or kills the server after some bytes.
    #[derive(Default)]
    struct Script {
        answers: Vec<Clash>,
        asked: Vec<String>,
        stop_at: Option<u64>,
        kill_at: Option<(u64, u32)>,
        /// Runs once, after the first bytes: what another program does during the copy.
        meanwhile: Option<Box<dyn FnOnce()>>,
    }

    impl<R: Read, W: Write> Watch<R, W> for Script {
        fn go_on(&mut self, _: &mut Sftp<R, W>, progress: &Progress) -> bool {
            if let Some((_, pid)) = self.kill_at.filter(|(at, _)| progress.bytes >= *at) {
                // SAFETY: the test's own server.
                unsafe { libc::kill(pid as i32, libc::SIGKILL) };
            }
            if progress.bytes > 0
                && let Some(act) = self.meanwhile.take()
            {
                act();
            }
            self.stop_at.is_none_or(|at| progress.bytes < at)
        }
        fn clash(&mut self, _: &mut Sftp<R, W>, name: &str) -> Option<Clash> {
            self.asked.push(name.to_owned());
            (!self.answers.is_empty()).then(|| self.answers.remove(0))
        }
    }

    struct Place {
        server: Server,
        sftp: Client,
        root: String,
        here: PathBuf,
    }

    /// A server folder `root` and a local folder `here`. None where the system has no `sftp-server`.
    fn place(name: &str) -> Option<Place> {
        let (server, sftp, root) = start(name)?;
        fs::create_dir(server.dir.join("here")).unwrap();
        let here = dunce::canonicalize(server.dir.join("here")).unwrap();
        Some(Place { server, sftp, root, here })
    }

    impl Place {
        fn run(&mut self, way: &Way, clash: Clash, script: &mut Script) -> (Result<Report, Error>, Option<String>) {
            let mut temp = None;
            let done = run(&mut self.sftp, way, By::User, clash, script, &mut temp);
            (done, temp)
        }
        /// As a `cozzle` command, whose local paths have no links.
        fn command(&mut self, way: &Way, script: &mut Script) -> Result<Report, Error> {
            run(&mut self.sftp, way, By::Command, Clash::Replace, script, &mut None)
        }
        fn down(&self, name: &str) -> Way {
            Way::Down { dir: self.root.clone(), name: name.into(), to: self.here.clone() }
        }
        fn up(&self, name: &str) -> Way {
            Way::Up { from: self.here.join(name), to: self.root.clone() }
        }
        /// Relative paths of everything in a folder, sorted.
        fn tree(dir: impl AsRef<Path>) -> Vec<String> {
            fn add(base: &Path, dir: &Path, out: &mut Vec<String>) {
                for entry in fs::read_dir(dir).unwrap().flatten() {
                    out.push(entry.path().strip_prefix(base).unwrap().to_str().unwrap().to_owned());
                    if entry.file_type().unwrap().is_dir() {
                        add(base, &entry.path(), out);
                    }
                }
            }
            let mut out = Vec::new();
            add(dir.as_ref(), dir.as_ref(), &mut out);
            out.sort();
            out
        }
    }

    /// `app/` with a file, a folder, and links that lead out of it.
    fn fill(dir: &Path, outside: &Path) {
        fs::create_dir_all(dir.join("app/sub/empty")).unwrap();
        fs::write(dir.join("app/a.txt"), "a").unwrap();
        fs::write(dir.join("app/sub/b.txt"), "bb").unwrap();
        symlink(outside, dir.join("app/link")).unwrap();
        symlink("a.txt", dir.join("app/near")).unwrap();
        fs::write(dir.join("app/sub/nul.txt"), "x").unwrap();
    }

    #[test]
    fn folders_go_both_ways_without_links_and_odd_names() {
        let Some(mut p) = place("folders") else { return };
        let (root, here) = (PathBuf::from(&p.root), p.here.clone());
        for way in [p.down("app"), p.up("app")] {
            for dir in [&root, &here] {
                let _ = fs::remove_dir_all(dir);
                fs::create_dir(dir).unwrap();
            }
            let is_down = matches!(way, Way::Down { .. });
            let (from, to) = if is_down { (&root, &here) } else { (&here, &root) };
            fill(from, &p.server.dir);
            let (report, temp) = p.run(&way, Clash::Ask, &mut Script::default());
            let mut report = report.unwrap();
            report.skipped.sort_by(|a, b| a.0.cmp(&b.0));
            assert_eq!((report.files, report.bytes, report.name.as_str(), temp), (2, 3, "app", None));
            let skipped = [("app/link", Why::Link), ("app/near", Why::Link), ("app/sub/nul.txt", Why::Name)];
            assert_eq!(report.skipped, skipped.map(|(n, w)| (n.to_owned(), w)));
            assert_eq!(Place::tree(to), ["app", "app/a.txt", "app/sub", "app/sub/b.txt", "app/sub/empty"]);
        }
    }

    #[test]
    fn a_chosen_link_gives_the_file_it_leads_to() {
        let Some(mut p) = place("links") else { return };
        fs::write(p.server.dir.join("real"), "real").unwrap();
        symlink(p.server.dir.join("real"), format!("{}/link", p.root)).unwrap();
        symlink("/etc", format!("{}/folder", p.root)).unwrap();
        let report = p.run(&p.down("link"), Clash::Ask, &mut Script::default()).0.unwrap();
        assert_eq!((report.files, report.name.as_str()), (1, "link"));
        assert_eq!(fs::read_to_string(p.here.join("link")).unwrap(), "real");
        assert!(fs::symlink_metadata(p.here.join("link")).unwrap().is_file());
        let report = p.run(&p.down("folder"), Clash::Ask, &mut Script::default()).0.unwrap();
        assert_eq!((report.files, report.skipped), (0, vec![("folder".to_owned(), Why::Link)]));
    }

    #[test]
    fn a_link_the_user_uploads_sends_its_file_and_a_command_sends_none() {
        let Some(mut p) = place("up-links") else { return };
        fs::write(p.server.dir.join("real"), "real").unwrap();
        symlink("../real", p.here.join("link")).unwrap();
        symlink("/etc", p.here.join("folder")).unwrap();
        let report = p.command(&p.up("link"), &mut Script::default()).unwrap();
        assert_eq!((report.files, &report.skipped[0].1), (0, &Why::Link));
        let report = p.run(&p.up("link"), Clash::Ask, &mut Script::default()).0.unwrap();
        assert_eq!((report.files, report.name.as_str()), (1, "link"));
        assert_eq!(fs::read_to_string(format!("{}/link", p.root)).unwrap(), "real");
        let report = p.run(&p.up("folder"), Clash::Ask, &mut Script::default()).0.unwrap();
        assert_eq!((report.files, report.skipped), (0, vec![("folder".to_owned(), Why::Link)]));
    }

    #[test]
    fn a_command_keeps_out_of_git_folders() {
        let Some(mut p) = place("git") else { return };
        let root = PathBuf::from(&p.root);
        for dir in [&root, &p.here] {
            for git in ["app/.git/hooks", "app/sub/.GIT", "app/git~1"] {
                fs::create_dir_all(dir.join(git)).unwrap();
                fs::write(dir.join(git).join("x"), "x").unwrap();
            }
            fs::write(dir.join("app/ok"), "ok").unwrap();
        }
        symlink(root.join("app/.git"), root.join("plain")).unwrap();
        symlink(root.join("app/.git/hooks/x"), root.join("hook")).unwrap();
        let report = p.command(&p.down("hook"), &mut Script::default()).unwrap();
        assert_eq!((report.files, report.skipped), (0, vec![("hook".to_owned(), Why::Link)]));
        for way in [p.down("app"), p.up("app")] {
            let report = p.command(&way, &mut Script::default()).unwrap();
            let mut left: Vec<_> = report.skipped.iter().map(|(name, _)| name.as_str()).collect();
            left.sort();
            assert_eq!((report.files, left), (1, vec!["app/.git", "app/git~1", "app/sub/.GIT"]));
        }
        for dir in ["app/.git/hooks", "plain", "plain/hooks"] {
            let far = format!("{}/{dir}", p.root);
            let up = Way::Up { from: p.here.join("app/ok"), to: far.clone() };
            let down = Way::Down { dir: far, name: "x".into(), to: p.here.clone() };
            assert!(p.command(&up, &mut Script::default()).is_err() && p.command(&down, &mut Script::default()).is_err(), "{dir}");
        }
        // The user may copy a whole repository.
        assert_eq!(p.run(&p.down("app"), Clash::Replace, &mut Script::default()).0.unwrap().files, 4);
    }

    #[test]
    fn a_private_file_stays_private() {
        use std::os::unix::fs::PermissionsExt as _;
        let Some(mut p) = place("mode") else { return };
        let root = PathBuf::from(&p.root);
        let (old, plain) = (p.here.join("old"), p.here.join("plain"));
        for path in [root.join("old"), root.join("new"), old.clone(), plain.clone()] {
            fs::write(path, "x").unwrap();
        }
        fs::set_permissions(&old, fs::Permissions::from_mode(0o600)).unwrap();
        for name in ["old", "new"] {
            p.run(&p.down(name), Clash::Replace, &mut Script::default()).0.unwrap();
        }
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&old), mode(&p.here.join("new"))), (0o600, mode(&plain)));
    }

    /// Another program swaps a folder for a link while a copy runs.
    #[test]
    fn a_folder_swapped_during_the_copy_leads_nowhere() {
        let Some(mut p) = place("swap") else { return };
        let (root, here) = (PathBuf::from(&p.root), p.here.clone());
        let secret = dunce::canonicalize(&p.server.dir).unwrap().join("secret");
        fs::create_dir(&secret).unwrap();
        fs::write(secret.join("b"), "secret").unwrap();
        for way in [p.down("app"), p.up("app")] {
            for dir in [&root, &here] {
                let _ = fs::remove_dir_all(dir);
                fs::create_dir(dir).unwrap();
            }
            let is_down = matches!(way, Way::Down { .. });
            let from = if is_down { &root } else { &here };
            fs::create_dir_all(from.join("app/z")).unwrap();
            fs::write(from.join("app/a"), vec![1; 3 << 20]).unwrap();
            fs::write(from.join("app/z/b"), "fine").unwrap();
            let (app, aside, to) = (here.join("app"), here.join("aside"), secret.clone());
            let swap = move || {
                fs::rename(&app, &aside).unwrap();
                symlink(&to, &app).unwrap();
            };
            let mut script = Script { meanwhile: Some(Box::new(swap)), ..Default::default() };
            let report = p.command(&way, &mut script).unwrap();
            assert!(script.meanwhile.is_none());
            // Every later step is refused, and the first file stays in the folder it was started in.
            assert!(report.files <= 1 && !report.skipped.is_empty(), "{report:?}");
            assert_eq!(Place::tree(&secret), ["b"]);
            assert_eq!(fs::read_to_string(secret.join("b")).unwrap(), "secret");
            assert!(!root.join("app/z/b").is_file() || fs::read_to_string(root.join("app/z/b")).unwrap() == "fine");
        }
        // The same at the top, before the copy starts.
        fs::remove_dir_all(&here).unwrap();
        symlink(&secret, &here).unwrap();
        assert!(p.command(&p.down("app"), &mut Script::default()).is_err());
        assert!(p.command(&p.up("b"), &mut Script::default()).is_err());
        assert_eq!(Place::tree(&secret), ["b"]);
    }

    #[test]
    fn a_clash_does_what_was_chosen() {
        let Some(mut p) = place("clash") else { return };
        let (root, here) = (PathBuf::from(&p.root), p.here.clone());
        for way in [p.down("f.txt"), p.up("f.txt")] {
            let is_down = matches!(way, Way::Down { .. });
            let (from, to) = if is_down { (&root, &here) } else { (&here, &root) };
            let mut check = |clash, answers: Vec<Clash>, files: &[&str], kept: &str| {
                let _ = fs::remove_file(to.join("f (2).txt"));
                fs::write(from.join("f.txt"), "new").unwrap();
                fs::write(to.join("f.txt"), "old").unwrap();
                let mut script = Script { answers, ..Default::default() };
                let done = p.run(&way, clash, &mut script).0;
                assert_eq!(Place::tree(to), files);
                assert_eq!(fs::read_to_string(to.join("f.txt")).unwrap(), kept);
                assert_eq!(script.asked.len(), usize::from(clash == Clash::Ask));
                done
            };
            let one = ["f.txt"];
            assert_eq!(check(Clash::Replace, vec![], &one, "new").unwrap().files, 1);
            assert_eq!(check(Clash::Ask, vec![Clash::Replace], &one, "new").unwrap().files, 1);
            let skipped = check(Clash::Ask, vec![Clash::Skip], &one, "old").unwrap();
            assert_eq!(skipped.skipped, [("f.txt".to_owned(), Why::Exists)]);
            let both = check(Clash::Ask, vec![Clash::KeepBoth], &["f (2).txt", "f.txt"], "old").unwrap();
            assert_eq!(both.name, "f (2).txt");
            assert_eq!(check(Clash::Fail, vec![], &one, "old"), Err(Error::Exists("f.txt".into())));
            // No answer: the user cancelled.
            assert_eq!(check(Clash::Ask, vec![], &one, "old"), Err(Error::Cancelled));
        }
    }

    #[test]
    fn a_link_or_folder_in_the_way_is_never_written_through() {
        let Some(mut p) = place("in-the-way") else { return };
        let secret = p.server.dir.join("secret");
        fs::create_dir(&secret).unwrap();
        fs::write(secret.join("a.txt"), "keep").unwrap();
        let (root, here) = (PathBuf::from(&p.root), p.here.clone());
        fill(&here, &secret);
        // A link with the name of the folder leads elsewhere: nothing goes there.
        symlink(&secret, root.join("app")).unwrap();
        let report = p.run(&p.up("app"), Clash::Replace, &mut Script::default()).0.unwrap();
        assert_eq!((report.files, report.skipped.last().unwrap().1.clone()), (0, Why::Exists));
        assert_eq!(Place::tree(&secret), ["a.txt"]);
        // A link with the name of a file is replaced itself.
        fs::write(here.join("f"), "new").unwrap();
        symlink(secret.join("a.txt"), root.join("f")).unwrap();
        assert_eq!(p.run(&p.up("f"), Clash::Replace, &mut Script::default()).0.unwrap().files, 1);
        assert_eq!(fs::read_to_string(secret.join("a.txt")).unwrap(), "keep");
        assert!(fs::symlink_metadata(root.join("f")).unwrap().is_file());
        fs::remove_file(here.join("f")).unwrap();
        symlink(secret.join("a.txt"), here.join("f")).unwrap();
        assert_eq!(p.run(&p.down("f"), Clash::Replace, &mut Script::default()).0.unwrap().files, 1);
        assert_eq!(fs::read_to_string(secret.join("a.txt")).unwrap(), "keep");
        // A folder with the name of a file stays.
        fs::remove_file(here.join("f")).unwrap();
        fs::create_dir(here.join("f")).unwrap();
        assert_eq!(p.run(&p.down("f"), Clash::Replace, &mut Script::default()).0.unwrap().files, 0);
        assert!(here.join("f").is_dir());
    }

    #[test]
    fn cancel_leaves_the_old_file_and_nothing_else() {
        let Some(mut p) = place("cancel") else { return };
        let (root, here) = (PathBuf::from(&p.root), p.here.clone());
        for way in [p.down("f"), p.up("f")] {
            let is_down = matches!(way, Way::Down { .. });
            let (from, to) = if is_down { (&root, &here) } else { (&here, &root) };
            fs::write(from.join("f"), vec![1; 5 << 20]).unwrap();
            fs::write(to.join("f"), "old").unwrap();
            let mut script = Script { stop_at: Some(1 << 20), ..Default::default() };
            assert_eq!(p.run(&way, Clash::Replace, &mut script), (Err(Error::Cancelled), None));
            assert_eq!(Place::tree(to), ["f"]);
            assert_eq!(fs::read_to_string(to.join("f")).unwrap(), "old");
        }
    }

    #[test]
    fn a_lost_connection_harms_nothing_and_names_what_is_left() {
        for is_down in [true, false] {
            let Some(mut p) = place("lost") else { return };
            let (root, here) = (PathBuf::from(&p.root), p.here.clone());
            let (from, to) = if is_down { (&root, &here) } else { (&here, &root) };
            fs::write(from.join("f"), vec![1; 5 << 20]).unwrap();
            fs::write(to.join("f"), "old").unwrap();
            let way = if is_down { p.down("f") } else { p.up("f") };
            let mut script = Script { kill_at: Some((1 << 20, p.server.child.id())), ..Default::default() };
            let (done, temp) = p.run(&way, Clash::Replace, &mut script);
            assert!(matches!(done, Err(Error::Lost(_))));
            assert_eq!(fs::read_to_string(to.join("f")).unwrap(), "old");
            let left: Vec<String> = Place::tree(to).into_iter().filter(|n| n != "f").collect();
            let named: Vec<String> = temp.iter().map(|t| t.rsplit('/').next().unwrap().to_owned()).collect();
            assert_eq!(left, named, "only the named file on the server");
            assert_eq!(left.len(), usize::from(!is_down));
        }
    }

    #[test]
    fn a_folder_is_kept_beside_or_refused_as_a_whole() {
        let Some(mut p) = place("whole") else { return };
        let root = PathBuf::from(&p.root);
        fs::create_dir(p.here.join("app")).unwrap();
        fs::write(p.here.join("app/new"), "new").unwrap();
        fs::create_dir(root.join("app")).unwrap();
        let way = p.up("app");
        assert_eq!(p.run(&way, Clash::Fail, &mut Script::default()).0, Err(Error::Exists("app".into())));
        assert_eq!(Place::tree(&root), ["app"]);
        assert_eq!(p.run(&way, Clash::KeepBoth, &mut Script::default()).0.unwrap().name, "app (2)");
        assert_eq!(Place::tree(&root), ["app", "app (2)", "app (2)/new"]);
    }

    #[test]
    fn one_unreadable_file_does_not_stop_a_folder() {
        use std::os::unix::fs::PermissionsExt as _;
        let Some(mut p) = place("unreadable") else { return };
        fs::create_dir(format!("{}/app", p.root)).unwrap();
        fs::write(format!("{}/app/ok", p.root), "ok").unwrap();
        let closed = format!("{}/app/closed", p.root);
        fs::write(&closed, "x").unwrap();
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
        if File::open(&closed).is_ok() {
            return; // root reads everything
        }
        let report = p.run(&p.down("app"), Clash::Ask, &mut Script::default()).0.unwrap();
        assert_eq!((report.files, report.skipped), (1, vec![("app/closed".to_owned(), Why::Failed(Error::Permission))]));
        fs::remove_file(format!("{}/app/ok", p.root)).unwrap();
        let way = Way::Down { dir: format!("{}/app", p.root), name: "closed".into(), to: p.here.clone() };
        assert_eq!(p.run(&way, Clash::Ask, &mut Script::default()).0, Err(Error::Permission));
    }
}
