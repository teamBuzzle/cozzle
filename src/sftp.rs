//! A small SFTP (version 3) client over the pipes of one running `ssh -s <host> sftp`: lists folders and
//! streams files. ssh does the sign-in and the encryption, this only speaks the file protocol.
//! One connection serves many calls, so Windows, whose ssh cannot share connections, signs in once.
//! It also works on servers that allow SFTP but no shell.
//!
//! The server is not trusted: every length and answer is checked, and names are only returned.

use std::io::{self, Read, Write};

const INIT: u8 = 1;
const VERSION: u8 = 2;
const OPEN: u8 = 3;
const CLOSE: u8 = 4;
const READ: u8 = 5;
const WRITE: u8 = 6;
const LSTAT: u8 = 7;
const FSETSTAT: u8 = 10;
const OPENDIR: u8 = 11;
const READDIR: u8 = 12;
const REMOVE: u8 = 13;
const MKDIR: u8 = 14;
const REALPATH: u8 = 16;
const STAT: u8 = 17;
const RENAME: u8 = 18;
const STATUS: u8 = 101;
const HANDLE: u8 = 102;
const DATA: u8 = 103;
const NAME: u8 = 104;
const ATTRS: u8 = 105;
const EXTENDED: u8 = 200;

const OK: u32 = 0;
const EOF: u32 = 1;
const NO_SUCH_FILE: u32 = 2;
const PERMISSION_DENIED: u32 = 3;

/// Largest answer accepted. Servers send at most about 256 KiB.
const MAX_PACKET: usize = 1024 * 1024;
/// Every server must take reads and writes of this size.
const CHUNK: usize = 32 * 1024;
/// Requests under way at once, so a slow line is not waited for once per chunk.
const WINDOW: usize = 32;
/// The most a transfer holds in memory.
const PIECE: usize = CHUNK * WINDOW;
/// Names one folder listing keeps at most.
const MAX_NAMES: usize = 100_000;
/// The most bytes of one listing.
const MAX_LIST: usize = 64 * 1024 * 1024;
/// How much longer than the server said a file may get while it is copied, such as a log.
const MAX_GROWTH: u64 = 1024 * 1024 * 1024;
const POSIX_RENAME: &[u8] = b"posix-rename@openssh.com";
/// The client's greeting, for version 3. A server that speaks SFTP answers it.
pub const HELLO: [u8; 9] = [0, 0, 0, 5, INIT, 0, 0, 0, 3];

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// The connection is gone or the server broke the protocol: start a new one.
    Lost(String),
    NotFound,
    Permission,
    /// A folder with more names than are kept.
    TooMany,
    /// Something with this name is there already.
    Exists(String),
    /// The user stopped it.
    Cancelled,
    /// What the server said.
    Server(String),
    /// What this computer said about its own file.
    Local(String),
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Lost(e.to_string())
    }
}

type Result<T> = std::result::Result<T, Error>;

fn broken() -> Error {
    Error::Lost("unexpected SFTP answer".into())
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Attrs {
    pub size: Option<u64>,
    /// File type and permission bits.
    pub mode: Option<u32>,
    /// Seconds since 1970.
    pub mtime: Option<u32>,
}

/// What a name in a folder is. A link is never followed here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File,
    Link,
    /// A pipe or device, which could block the connection for good.
    Special,
}

impl Attrs {
    /// Servers that leave the type out are taken to mean a regular file.
    pub fn kind(&self) -> Kind {
        match self.mode.map_or(0, |m| m & 0o170_000) {
            0o040_000 => Kind::Folder,
            0o120_000 => Kind::Link,
            0 | 0o100_000 => Kind::File,
            _ => Kind::Special,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// As the server sent it, so never a path to use before `sftp_transfer::name_ok`.
    pub name: String,
    pub kind: Kind,
    pub attrs: Attrs,
}

/// Reads fields of one answer. Every getter fails instead of reading past the end.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n).ok_or_else(broken)?;
        self.0 = rest;
        Ok(head)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().map_err(|_| broken())?))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_be_bytes(self.take(8)?.try_into().map_err(|_| broken())?))
    }
    fn bytes(&mut self) -> Result<&'a [u8]> {
        let n = self.u32()? as usize;
        self.take(n)
    }
    fn attrs(&mut self) -> Result<Attrs> {
        let flags = self.u32()?;
        let mut attrs = Attrs::default();
        if flags & 1 != 0 {
            attrs.size = Some(self.u64()?);
        }
        if flags & 2 != 0 {
            self.take(8)?;
        }
        if flags & 4 != 0 {
            attrs.mode = Some(self.u32()?);
        }
        if flags & 8 != 0 {
            self.take(4)?;
            attrs.mtime = Some(self.u32()?);
        }
        if flags & 0x8000_0000 != 0 {
            for _ in 0..self.u32()? {
                self.bytes()?;
                self.bytes()?;
            }
        }
        Ok(attrs)
    }
}

fn put(body: &mut Vec<u8>, bytes: &[u8]) {
    body.extend((bytes.len() as u32).to_be_bytes());
    body.extend(bytes);
}

fn one(bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 4);
    put(&mut body, bytes);
    body
}

struct Answer {
    kind: u8,
    id: u32,
    body: Vec<u8>,
}

impl Answer {
    /// The error in a status answer. `Ok` for status 0.
    fn status(&self) -> Result<()> {
        if self.kind != STATUS {
            return Err(broken());
        }
        let mut fields = Fields(&self.body);
        match fields.u32()? {
            OK => Ok(()),
            NO_SUCH_FILE => Err(Error::NotFound),
            PERMISSION_DENIED => Err(Error::Permission),
            code => {
                let said = fields.bytes().unwrap_or_default();
                let said: String = String::from_utf8_lossy(said).chars().filter(|c| !c.is_control()).take(300).collect();
                Err(Error::Server(if said.is_empty() { format!("SFTP status {code}") } else { said }))
            }
        }
    }
    fn is_eof(&self) -> bool {
        self.kind == STATUS && self.body.get(..4) == Some(&EOF.to_be_bytes())
    }
    /// The fields, when the answer has the kind asked for; the server's error otherwise.
    fn expect(&self, kind: u8) -> Result<Fields<'_>> {
        if self.kind == kind {
            return Ok(Fields(&self.body));
        }
        self.status()?;
        Err(broken())
    }
}

pub struct Sftp<R, W> {
    from: R,
    to: W,
    next: u32,
    posix_rename: bool,
}

impl<R: Read, W: Write> Sftp<R, W> {
    /// Greets the server. `from` and `to` are the program's standard output and input.
    pub fn start(from: R, to: W) -> Result<Self> {
        let mut sftp = Self { from, to, next: 0, posix_rename: false };
        sftp.to.write_all(&HELLO)?;
        sftp.to.flush()?;
        let packet = sftp.packet()?;
        let mut fields = Fields(&packet);
        if fields.take(1)? != [VERSION] || fields.u32()? < 3 {
            return Err(broken());
        }
        while !fields.0.is_empty() {
            let (name, version) = (fields.bytes()?, fields.bytes()?);
            sftp.posix_rename |= name == POSIX_RENAME && version == b"1";
        }
        Ok(sftp)
    }

    fn packet(&mut self) -> Result<Vec<u8>> {
        let mut size = [0; 4];
        self.from.read_exact(&mut size)?;
        let size = u32::from_be_bytes(size) as usize;
        // A login script that prints text lands here as a huge size.
        if size == 0 || size > MAX_PACKET {
            return Err(broken());
        }
        let mut packet = vec![0; size];
        self.from.read_exact(&mut packet)?;
        Ok(packet)
    }

    fn send(&mut self, kind: u8, body: &[u8]) -> Result<u32> {
        self.next = self.next.wrapping_add(1);
        let mut packet = Vec::with_capacity(body.len() + 9);
        packet.extend((body.len() as u32 + 5).to_be_bytes());
        packet.push(kind);
        packet.extend(self.next.to_be_bytes());
        packet.extend(body);
        self.to.write_all(&packet)?;
        self.to.flush()?;
        Ok(self.next)
    }

    fn answer(&mut self) -> Result<Answer> {
        let packet = self.packet()?;
        let mut fields = Fields(&packet);
        let kind = fields.take(1)?[0];
        let id = fields.u32()?;
        Ok(Answer { kind, id, body: fields.0.to_vec() })
    }

    fn call(&mut self, kind: u8, body: &[u8]) -> Result<Answer> {
        let id = self.send(kind, body)?;
        let answer = self.answer()?;
        if answer.id == id { Ok(answer) } else { Err(broken()) }
    }

    fn attrs(&mut self, kind: u8, path: &[u8]) -> Result<Attrs> {
        self.call(kind, &one(path))?.expect(ATTRS)?.attrs()
    }

    /// What `path` is itself, which may be a link.
    pub fn lstat(&mut self, path: &str) -> Result<Attrs> {
        self.attrs(LSTAT, path.as_bytes())
    }

    /// What `path` is, following links.
    pub fn stat(&mut self, path: &str) -> Result<Attrs> {
        self.attrs(STAT, path.as_bytes())
    }

    /// The absolute path on the server with every link resolved. `.` is the sign-in folder.
    pub fn realpath(&mut self, path: &str) -> Result<String> {
        let answer = self.call(REALPATH, &one(path.as_bytes()))?;
        let mut fields = answer.expect(NAME)?;
        if fields.u32()? != 1 {
            return Err(broken());
        }
        let real = String::from_utf8(fields.bytes()?.to_vec()).map_err(|_| broken())?;
        if real.starts_with('/') { Ok(real) } else { Err(broken()) }
    }

    fn handle(&mut self, kind: u8, body: &[u8]) -> Result<Vec<u8>> {
        Ok(self.call(kind, body)?.expect(HANDLE)?.bytes()?.to_vec())
    }

    fn close(&mut self, handle: &[u8]) -> Result<()> {
        self.call(CLOSE, &one(handle))?.status()
    }

    /// The names in a folder, in the server's order, without `.` and `..`.
    pub fn list(&mut self, dir: &str) -> Result<Vec<Entry>> {
        let handle = self.handle(OPENDIR, &one(dir.as_bytes()))?;
        let listed = self.list_open(&handle);
        self.close_after(&handle, listed)
    }

    fn list_open(&mut self, handle: &[u8]) -> Result<Vec<Entry>> {
        let mut names = Vec::new();
        let (mut seen, mut bytes) = (0usize, 0usize);
        loop {
            let answer = self.call(READDIR, &one(handle))?;
            if answer.is_eof() {
                return Ok(names);
            }
            bytes += answer.body.len();
            let mut fields = answer.expect(NAME)?;
            let count = fields.u32()?;
            seen = seen.saturating_add(count as usize);
            if count == 0 {
                return Err(broken());
            }
            if seen > MAX_NAMES || bytes > MAX_LIST {
                return Err(Error::TooMany);
            }
            for _ in 0..count {
                let name = String::from_utf8_lossy(fields.bytes()?).into_owned();
                let long = fields.bytes()?;
                let attrs = fields.attrs()?;
                let has_kind = attrs.mode.is_some_and(|m| m & 0o170_000 != 0);
                let kind = match long.first() {
                    Some(b'd') if !has_kind => Kind::Folder,
                    Some(b'l') if !has_kind => Kind::Link,
                    _ => attrs.kind(),
                };
                if !matches!(name.as_str(), "." | "..") {
                    names.push(Entry { name, kind, attrs });
                }
            }
        }
    }

    /// Closes `handle` unless the connection is gone, and passes `done` on.
    fn close_after<T>(&mut self, handle: &[u8], done: Result<T>) -> Result<T> {
        if matches!(done, Err(Error::Lost(_))) {
            return done;
        }
        // Some servers report a full disk only here.
        let closed = self.close(handle);
        done.and_then(|done| closed.map(|()| done))
    }

    pub fn mkdir(&mut self, path: &str) -> Result<()> {
        let mut body = one(path.as_bytes());
        body.extend(0u32.to_be_bytes());
        self.call(MKDIR, &body)?.status()
    }

    /// Writes the regular file at `path` to `out`. `size` is what the server said about it and only plans
    /// the requests. `go_on` runs between two pieces with the bytes so far, may make calls of its own, and
    /// stops the transfer with false.
    pub fn download(
        &mut self,
        path: &str,
        size: u64,
        out: &mut impl Write,
        go_on: &mut dyn FnMut(&mut Self, u64) -> bool,
    ) -> Result<u64> {
        let mut body = one(path.as_bytes());
        body.extend(1u32.to_be_bytes());
        body.extend(0u32.to_be_bytes());
        let handle = self.handle(OPEN, &body)?;
        let mut read = || -> Result<u64> {
            let mut done = 0;
            loop {
                let (piece, is_end) = self.read_piece(&handle, done, size)?;
                out.write_all(&piece).map_err(|e| Error::Local(e.to_string()))?;
                done += piece.len() as u64;
                if is_end {
                    return Ok(done);
                }
                if done.saturating_sub(size) > MAX_GROWTH {
                    return Err(Error::Local("the file is much larger than the server said".into()));
                }
                if !go_on(self, done) {
                    return Err(Error::Cancelled);
                }
            }
        };
        let done = read();
        self.close_after(&handle, done)
    }

    /// The bytes from `start` on, at most `PIECE`, and whether the file ends there.
    fn read_piece(&mut self, handle: &[u8], start: u64, size: u64) -> Result<(Vec<u8>, bool)> {
        // The whole known rest at once, then one request at a time until the server says the end.
        let left = size.saturating_sub(start).div_ceil(CHUNK as u64);
        let count = left.clamp(1, WINDOW as u64) as usize;
        let mut ids = Vec::with_capacity(count);
        for i in 0..count {
            let mut body = one(handle);
            body.extend((start + (i * CHUNK) as u64).to_be_bytes());
            body.extend((CHUNK as u32).to_be_bytes());
            ids.push(self.send(READ, &body)?);
        }
        // Answers may come in any order.
        let mut parts: Vec<Option<Answer>> = ids.iter().map(|_| None).collect();
        for _ in 0..count {
            let answer = self.answer()?;
            let at = ids.iter().position(|id| *id == answer.id).ok_or_else(broken)?;
            if parts[at].replace(answer).is_some() {
                return Err(broken());
            }
        }
        let mut bytes = Vec::new();
        for part in parts.into_iter().flatten() {
            if part.is_eof() {
                return Ok((bytes, true));
            }
            let mut fields = part.expect(DATA)?;
            let data = fields.bytes()?;
            if data.is_empty() || data.len() > CHUNK {
                return Err(broken());
            }
            bytes.extend(data);
            // A short part leaves a gap before the next one: the next piece asks again from here.
            if data.len() < CHUNK {
                break;
            }
        }
        Ok((bytes, false))
    }

    /// Creates `path`, which must not exist, with what `from` gives. `mode`: the permissions of the file
    /// it will replace. `go_on` as in `download`.
    pub fn upload(
        &mut self,
        from: &mut impl Read,
        path: &str,
        mode: Option<u32>,
        go_on: &mut dyn FnMut(&mut Self, u64) -> bool,
    ) -> Result<u64> {
        let mut body = one(path.as_bytes());
        // Write, create, and fail if it exists. A file that replaces one starts private.
        body.extend((0x02u32 | 0x08 | 0x20).to_be_bytes());
        match mode {
            Some(_) => {
                body.extend(4u32.to_be_bytes());
                body.extend(0o600u32.to_be_bytes());
            }
            None => body.extend(0u32.to_be_bytes()),
        }
        let handle = self.handle(OPEN, &body)?;
        let mut write = || -> Result<u64> {
            let mut piece = Vec::with_capacity(PIECE);
            let mut done = 0;
            loop {
                piece.clear();
                from.by_ref().take(PIECE as u64).read_to_end(&mut piece).map_err(|e| Error::Local(e.to_string()))?;
                self.write_piece(&handle, done, &piece)?;
                done += piece.len() as u64;
                if piece.len() < PIECE {
                    break;
                }
                if !go_on(self, done) {
                    return Err(Error::Cancelled);
                }
            }
            if let Some(mode) = mode {
                let mut body = one(&handle);
                body.extend(4u32.to_be_bytes());
                body.extend((mode & 0o7777).to_be_bytes());
                self.call(FSETSTAT, &body)?.status()?;
            }
            Ok(done)
        };
        let done = write();
        self.close_after(&handle, done)
    }

    fn write_piece(&mut self, handle: &[u8], start: u64, bytes: &[u8]) -> Result<()> {
        let mut ids = Vec::with_capacity(WINDOW);
        for (i, chunk) in bytes.chunks(CHUNK).enumerate() {
            let mut body = one(handle);
            body.extend((start + (i * CHUNK) as u64).to_be_bytes());
            put(&mut body, chunk);
            ids.push(self.send(WRITE, &body)?);
        }
        // Every answer is read even after a failure, so the next call gets its own.
        let mut failed = Ok(());
        while !ids.is_empty() {
            let answer = self.answer()?;
            let at = ids.iter().position(|id| *id == answer.id).ok_or_else(broken)?;
            ids.swap_remove(at);
            match answer.status() {
                Err(Error::Lost(e)) => return Err(Error::Lost(e)),
                status => failed = failed.and(status),
            }
        }
        failed
    }

    /// Removes a file or link, never a folder.
    pub fn remove(&mut self, path: &str) -> Result<()> {
        self.call(REMOVE, &one(path.as_bytes()))?.status()
    }

    /// Renames `from` to `to`, where nothing may be: the server refuses it otherwise.
    pub fn rename(&mut self, from: &str, to: &str) -> Result<()> {
        let mut body = one(from.as_bytes());
        put(&mut body, to.as_bytes());
        self.call(RENAME, &body)?.status()
    }

    /// Puts `temp` in the place of the file or link `path`.
    pub fn replace(&mut self, temp: &str, path: &str) -> Result<()> {
        if self.posix_rename {
            let mut body = one(POSIX_RENAME);
            put(&mut body, temp.as_bytes());
            put(&mut body, path.as_bytes());
            return self.call(EXTENDED, &body)?.status();
        }
        // Plain SFTP rename does not replace a file: move the old one aside, and back if it fails.
        let aside = format!("{temp}.old");
        self.rename(path, &aside)?;
        if let Err(e) = self.rename(temp, path) {
            self.rename(&aside, path)?;
            return Err(e);
        }
        self.remove(&aside)
    }
}

/// The system's own `sftp-server`, started directly: no ssh and no network.
#[cfg(all(test, unix))]
pub mod test_server {
    use super::Sftp;
    use std::path::PathBuf;
    use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

    pub type Client = Sftp<ChildStdout, ChildStdin>;

    pub struct Server {
        pub child: Child,
        pub dir: PathBuf,
    }

    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    pub fn program() -> Option<&'static str> {
        ["/usr/libexec/sftp-server", "/usr/lib/openssh/sftp-server", "/usr/libexec/openssh/sftp-server"]
            .into_iter()
            .find(|p| std::path::Path::new(p).exists())
    }

    /// A server with an empty folder `root`. None where the system has no `sftp-server`.
    pub fn start(name: &str) -> Option<(Server, Client, String)> {
        let program = program()?;
        let dir = std::env::temp_dir().join(format!("cozzle-sftp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("root")).unwrap();
        let mut child = Command::new(program).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let sftp = Sftp::start(child.stdout.take().unwrap(), child.stdin.take().unwrap()).unwrap();
        let root = dir.join("root").to_str().unwrap().to_owned();
        Some((Server { child, dir }, sftp, root))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::test_server::start;
    use super::*;

    fn always<T>(_: &mut T, _: u64) -> bool {
        true
    }

    #[test]
    fn streams_files_both_ways() {
        use std::os::unix::fs::PermissionsExt as _;
        let Some((_server, mut sftp, root)) = start("stream") else { return };
        // Larger than one piece and not a multiple of a chunk, then exactly one piece, then nothing.
        for size in [PIECE + 3 * CHUNK + 17, PIECE, 0] {
            let big: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
            let file = format!("{root}/a b'\"\n{size}");
            assert_eq!(sftp.upload(&mut big.as_slice(), &file, Some(0o100_640), &mut always), Ok(size as u64));
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o7777, 0o640);
            assert!(std::fs::read(&file).unwrap() == big);
            // The size a server reports can be wrong.
            for said in [size as u64, 0, size as u64 * 3] {
                let mut back = Vec::new();
                assert_eq!(sftp.download(&file, said, &mut back, &mut always), Ok(size as u64));
                assert!(back == big);
            }
        }
    }

    #[test]
    fn stops_between_pieces_and_the_connection_goes_on() {
        let Some((_server, mut sftp, root)) = start("stop") else { return };
        let file = format!("{root}/f");
        std::fs::write(&file, vec![1; 2 * PIECE]).unwrap();
        let mut seen = 0;
        let stopped = sftp.download(&file, 2 * PIECE as u64, &mut Vec::new(), &mut |sftp, done| {
            // A listing in the middle of a transfer.
            assert_eq!(sftp.list(&root).unwrap().len(), 1);
            seen = done;
            false
        });
        assert_eq!((stopped, seen), (Err(Error::Cancelled), PIECE as u64));
        let other = format!("{root}/g");
        let stopped = sftp.upload(&mut vec![1; 2 * PIECE].as_slice(), &other, None, &mut |_, _| false);
        assert_eq!(stopped, Err(Error::Cancelled));
        sftp.remove(&other).unwrap();
        assert_eq!(sftp.list(&root).unwrap().len(), 1);
    }

    #[test]
    fn renames_without_replacing_and_replaces_when_asked() {
        let Some((_server, mut sftp, root)) = start("rename") else { return };
        let path = |name: &str| format!("{root}/{name}");
        let read = |name: &str| std::fs::read_to_string(path(name)).unwrap();
        for posix_rename in [true, false] {
            sftp.posix_rename = posix_rename;
            std::fs::write(path("new"), "new").unwrap();
            std::fs::write(path("old"), "old").unwrap();
            assert!(sftp.rename(&path("new"), &path("old")).is_err());
            assert_eq!(read("old"), "old");
            sftp.replace(&path("new"), &path("old")).unwrap();
            assert_eq!(read("old"), "new");
            assert_eq!(sftp.list(&root).unwrap().len(), 1, "nothing is left aside");
        }
    }

    #[test]
    fn lists_kinds_sizes_and_dates() {
        let Some((_server, mut sftp, root)) = start("list") else { return };
        std::fs::write(format!("{root}/file"), "12345").unwrap();
        std::os::unix::fs::symlink("/etc", format!("{root}/link")).unwrap();
        sftp.mkdir(&format!("{root}/folder")).unwrap();
        assert!(sftp.mkdir(&format!("{root}/folder")).is_err());
        let mut list = sftp.list(&root).unwrap();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        let kinds: Vec<_> = list.iter().map(|e| (e.name.as_str(), e.kind)).collect();
        assert_eq!(kinds, [("file", Kind::File), ("folder", Kind::Folder), ("link", Kind::Link)]);
        assert_eq!(list[0].attrs.size, Some(5));
        assert!(list[0].attrs.mtime.is_some_and(|t| t > 1_700_000_000));
        assert_eq!(sftp.lstat(&format!("{root}/link")).unwrap().kind(), Kind::Link);
        assert_eq!(sftp.stat(&format!("{root}/link")).unwrap().kind(), Kind::Folder);
    }

    #[test]
    fn errors_are_told_apart_and_the_connection_goes_on() {
        let Some((_server, mut sftp, root)) = start("errors") else { return };
        let none = format!("{root}/none");
        assert_eq!(sftp.download(&none, 1, &mut Vec::new(), &mut always), Err(Error::NotFound));
        assert_eq!(sftp.list(&none), Err(Error::NotFound));
        assert_eq!(sftp.lstat(&none), Err(Error::NotFound));
        std::fs::write(&none, "x").unwrap();
        assert!(sftp.upload(&mut b"y".as_slice(), &none, None, &mut always).is_err(), "never over a file");
        assert_eq!(std::fs::read_to_string(&none).unwrap(), "x");
        assert!(sftp.realpath(".").unwrap().starts_with('/'));
    }

    #[test]
    fn a_dead_server_is_lost() {
        let Some((mut server, mut sftp, root)) = start("dead") else { return };
        server.child.kill().unwrap();
        server.child.wait().unwrap();
        assert!(matches!(sftp.list(&root), Err(Error::Lost(_))));
    }

    #[test]
    fn a_hostile_server_gets_an_error() {
        let hello = [0, 0, 0, 5, VERSION, 0, 0, 0, 3];
        let start = |bytes: Vec<u8>| Sftp::start(io::Cursor::new(bytes), Vec::new());
        // Text from a login script, an empty packet, a cut one, an old version.
        for bytes in [b"Welcome to the server\n".to_vec(), vec![0; 4], hello[..7].to_vec(), vec![0, 0, 0, 5, 2, 0, 0, 0, 2]] {
            assert!(matches!(start(bytes), Err(Error::Lost(_))));
        }
        let after = |packets: &[&[u8]]| {
            let mut bytes = hello.to_vec();
            packets.iter().for_each(|p| put(&mut bytes, p));
            start(bytes).unwrap()
        };
        let lost = |r: Result<Attrs>| assert!(matches!(r, Err(Error::Lost(_))));
        // Wrong request id, then a length past the end, then a count with nothing behind it.
        lost(after(&[&[ATTRS, 0, 0, 0, 9, 0, 0, 0, 0]]).stat("/"));
        let long = [NAME, 0, 0, 0, 1, 0, 0, 0, 1, 255, 255, 255, 255];
        assert!(matches!(after(&[&long]).realpath("/"), Err(Error::Lost(_))));
        lost(after(&[&[ATTRS, 0, 0, 0, 1, 128, 0, 0, 0, 255, 255, 255, 255]]).stat("/"));
        // Names without an end: the folder itself, again and again.
        let mut dots = vec![NAME, 0, 0, 0, 2];
        dots.extend((MAX_NAMES as u32 / 2 + 1).to_be_bytes());
        for _ in 0..=MAX_NAMES / 2 {
            put(&mut dots, b".");
            dots.extend([0; 8]);
        }
        let mut more = dots.clone();
        more[4] = 3;
        let open = [HANDLE, 0, 0, 0, 1, 0, 0, 0, 1, 7];
        let closed = [STATUS, 0, 0, 0, 4, 0, 0, 0, 0];
        assert_eq!(after(&[&open, &dots, &more, &closed]).list("/").err(), Some(Error::TooMany));
        // More data than asked for.
        let handle = [HANDLE, 0, 0, 0, 1, 0, 0, 0, 1, 7];
        let mut data = vec![DATA, 0, 0, 0, 2];
        put(&mut data, &vec![0; CHUNK + 1]);
        let read = after(&[&handle, &data]).download("/f", 1, &mut Vec::new(), &mut always);
        assert!(matches!(read, Err(Error::Lost(_))));
    }
}
