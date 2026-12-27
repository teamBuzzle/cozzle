//! Paths of image files in what a terminal shows, and the checks before one is opened. Anyone can print
//! a path (a server, a file shown with `cat`), so finding one opens nothing (`at`), and `local_file` asks
//! the system which volume a folder is on before it touches it: a network share, an automount or a device
//! is never reached.

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use gpui_cn::terminal::frame::TerminalRow;

use super::term_link::{Glyph, glyphs, parts};
use crate::media;

/// Longest text taken for a path.
const MAX_PATH: usize = 1024;
/// Rows a path may go on over, before and after the one under the pointer.
const MAX_ROWS: usize = 4;
/// Words to the left that may belong to a file name with spaces.
const MAX_WORDS: usize = 8;
/// Readings of one place that are looked up on disk.
const MAX_READINGS: usize = 24;
/// A program that breaks its own lines leaves at most this many columns free at the right.
const WRAP_SLACK: usize = 12;
const MAX_LINKS: usize = 40;

/// One way to read the text under the pointer as the path of an image.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub text: String,
    /// (visible row, first column, column after the last).
    pub parts: Vec<(usize, u16, u16)>,
}

/// The ways to read what is at `row` and `column`, the longest first. Only looks at the text.
pub fn at(rows: &[Arc<TerminalRow>], row: usize, column: u16, columns: u16) -> Vec<Reading> {
    let mut found: Vec<Reading> = Vec::new();
    for line in lines(rows, row, usize::from(columns)) {
        let is_under = |g: &Glyph| g.1 == row && (g.2..g.2 + g.3).contains(&column);
        let Some(pointer) = line.iter().position(is_under) else {
            continue;
        };
        for reading in readings(&line, pointer) {
            if !found.iter().any(|f| f.text == reading.text) {
                found.push(reading);
            }
        }
    }
    found.truncate(MAX_READINGS);
    found
}

fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '│' | '┃' | '║')
}

/// How a row goes on in the next one.
#[derive(Clone, Copy, PartialEq)]
enum Break {
    /// The terminal wrapped it.
    Soft,
    /// The program broke the line itself, as Claude Code does, and may have indented the next one.
    Hard,
    None,
}

fn break_after(rows: &[Arc<TerminalRow>], row: usize, columns: usize) -> Break {
    let Some(next) = rows.get(row + 1) else {
        return Break::None;
    };
    if rows[row].soft_wrapped {
        return Break::Soft;
    }
    let Some(end) = glyphs(row, &rows[row]).filter(|g| !is_blank(g.0)).last() else {
        return Break::None;
    };
    let next_word: usize = glyphs(row + 1, next)
        .skip_while(|g| is_blank(g.0))
        .take_while(|g| !is_blank(g.0))
        .map(|g| usize::from(g.3))
        .sum();
    // The next word would not have fitted here.
    let is_full = usize::from(end.2 + end.3) + 1 + next_word > columns.saturating_sub(WRAP_SLACK);
    if next_word > 0 && is_full { Break::Hard } else { Break::None }
}

/// The line around `row`: as the terminal wrapped it, and with the program's own line breaks undone,
/// once as breaks inside a word and once as breaks at a space.
fn lines(rows: &[Arc<TerminalRow>], row: usize, columns: usize) -> Vec<Vec<Glyph>> {
    if row >= rows.len() {
        return Vec::new();
    }
    let line = |is_joined: bool, space: bool| {
        let goes_on = |at: usize| match break_after(rows, at, columns) {
            Break::Hard => is_joined,
            kind => kind == Break::Soft,
        };
        let mut first = row;
        while first > 0 && row - first < MAX_ROWS && goes_on(first - 1) {
            first -= 1;
        }
        let mut last = row;
        while last - row < MAX_ROWS && goes_on(last) {
            last += 1;
        }
        let mut line: Vec<Glyph> = Vec::new();
        for at in first..=last {
            let is_start = at == first || !rows[at - 1].soft_wrapped;
            if at > first && is_start && space {
                let column = line.last().map_or(0, |g| g.2 + g.3);
                line.push((' ', at - 1, column, 0, None));
            }
            line.extend(glyphs(at, &rows[at]).skip_while(|g| is_start && is_blank(g.0)));
            if !rows[at].soft_wrapped {
                let end = line.iter().rposition(|g| !is_blank(g.0)).map_or(0, |i| i + 1);
                line.truncate(end);
            }
        }
        line
    };
    let mut lines = vec![line(false, false)];
    let joined = line(true, false);
    if joined != lines[0] {
        lines.push(joined);
        lines.push(line(true, true));
    }
    lines
}

fn readings(line: &[Glyph], pointer: usize) -> Vec<Reading> {
    let text = |from: usize, to: usize| line[from..to].iter().map(|g| g.0).collect::<String>();
    // A link that a program marked names its target itself; the text on it may say anything.
    if let Some(uri) = &line[pointer].4 {
        let is_other = |g: &Glyph| g.4.as_ref() != Some(uri);
        let first = line[..pointer].iter().rposition(is_other).map_or(0, |i| i + 1);
        let last = line[pointer..].iter().position(is_other).map_or(line.len(), |i| pointer + i);
        if !uri.starts_with("file://") || !media::is_media(Path::new(&**uri)) {
            return Vec::new();
        }
        return vec![Reading { text: uri.to_string(), parts: parts(&line[first..last]) }];
    }
    let is_gap = |i: usize| is_blank(line[i].0);
    let is_address = |text: &str| text.contains("://") && !text.contains("file://");
    let word = (0..pointer).rev().find(|i| is_gap(*i)).map_or(0, |i| i + 1);
    let word_end = (pointer..line.len()).find(|i| is_gap(*i)).unwrap_or(line.len());
    if is_gap(pointer) || is_address(&text(word, word_end)) {
        return Vec::new();
    }
    let ends: Vec<usize> =
        (pointer + 1..=line.len().min(pointer + MAX_PATH)).filter(|end| ends_image(line, *end)).take(2).collect();
    let mut found = Vec::new();
    for start in starts(line, pointer).into_iter().rev() {
        for end in ends.iter().rev() {
            let text = text(start, *end);
            if !is_address(&text) {
                found.push(Reading { text, parts: parts(&line[start..*end]) });
            }
        }
    }
    found
}

/// Where a path that covers `pointer` can begin, the nearest first.
fn starts(line: &[Glyph], pointer: usize) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut words = 0;
    for at in (pointer.saturating_sub(MAX_PATH)..=pointer).rev() {
        // Each goes with up to two ends.
        if starts.len() >= MAX_READINGS / 2 {
            break;
        }
        if is_blank(line[at].0) {
            words += 1;
            if words > MAX_WORDS {
                break;
            }
            continue;
        }
        let opens = |c: char| is_blank(c) || matches!(c, '"' | '\'' | '`' | '(' | '[' | '{' | '<' | '=' | ',');
        if at > 0 && !opens(line[at - 1].0) {
            continue;
        }
        // `@shot.png`, as a prompt names a file.
        if line[at].0 == '@' && at < pointer {
            starts.push(at + 1);
        }
        starts.push(at);
        let head: String = line[at..line.len().min(at + 7)].iter().map(|g| g.0).collect();
        if ["/", "~/", "./", "../", "file://"].iter().any(|s| head.starts_with(s)) || has_drive(&head) {
            break;
        }
    }
    starts
}

/// `C:\` or `C:/`.
fn has_drive(text: &str) -> bool {
    matches!(text.as_bytes(), [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic())
}

/// Whether the name of an image file can end before `end`: `.png` there, and nothing that goes on with
/// the name. `:12`, a bracket or a full stop after it is not part of it.
fn ends_image(line: &[Glyph], end: usize) -> bool {
    let next = |i: usize| line.get(end + i).map(|g| g.0);
    let goes_on = match next(0) {
        Some('.') => next(1).is_some_and(|c| c.is_ascii_alphanumeric()),
        Some(c) => c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '/' | '\\'),
        None => false,
    };
    /// `.jpeg` and the other longest ones.
    const LONGEST: usize = 5;
    let tail: String = line[end.saturating_sub(LONGEST)..end].iter().map(|g| g.0).collect();
    !goes_on && tail.rfind('.').is_some_and(|dot| media::is_media(Path::new(&format!("x{}", &tail[dot..]))))
}

/// The place `text` names for a program that runs in `cwd`.
pub fn to_path(text: &str, cwd: &Path, home: Option<&Path>) -> Option<PathBuf> {
    // Before `\\` is read as an escaped backslash.
    if text.starts_with(r"\\") {
        return None;
    }
    let text = match text.strip_prefix("file://") {
        Some(rest) => {
            // `file://server/…` is a share, or a file of the computer that printed it.
            let path = rest.strip_prefix("localhost").unwrap_or(rest);
            let path = percent_decode(path.starts_with('/').then_some(path)?)?;
            if has_drive(path.get(1..).unwrap_or_default()) { path[1..].to_owned() } else { path }
        }
        None if cfg!(windows) => text.to_owned(),
        None => unescape(text),
    };
    let is_share = text.starts_with("//") || text.starts_with(r"\\");
    if is_share || text.len() > MAX_PATH || text.contains(char::is_control) {
        return None;
    }
    let path = match text.strip_prefix("~/") {
        Some(rest) => home?.join(rest),
        None => cwd.join(text),
    };
    path.is_absolute().then_some(path)
}

/// `a\ b.png` as a shell writes it.
fn unescape(text: &str) -> String {
    let mut chars = text.chars().peekable();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match chars.peek() {
            Some(next) if c == '\\' && !next.is_alphanumeric() => out.extend(chars.next()),
            _ => out.push(c),
        }
    }
    out
}

fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = text.bytes();
    let mut out = Vec::new();
    let digit = |byte: Option<u8>| char::from(byte?).to_digit(16);
    while let Some(byte) = bytes.next() {
        let is_code = byte == b'%';
        out.push(if is_code { (digit(bytes.next())? * 16 + digit(bytes.next())?) as u8 } else { byte });
    }
    String::from_utf8(out).ok()
}

/// The real path of the regular file at `path`, links followed, when every folder on the way is on a
/// volume of this computer. Slow work: call it off the UI thread.
pub fn local_file(path: &Path) -> Option<PathBuf> {
    let volumes = Volumes::read();
    let pieces = |path: &Path| path.components().rev().map(|c| c.as_os_str().to_owned()).collect::<Vec<OsString>>();
    // The next piece is the last one.
    let mut left = pieces(path);
    let mut real = PathBuf::new();
    let mut links = 0;
    while let Some(piece) = left.pop() {
        match Path::new(&piece).components().next()? {
            Component::Prefix(prefix) => real = drive(prefix)?,
            Component::RootDir => real.push(std::path::MAIN_SEPARATOR_STR),
            Component::CurDir => {}
            Component::ParentDir => {
                real.pop();
            }
            Component::Normal(name) => {
                let next = real.join(name);
                if !volumes.is_local(&next) || is_special_name(name) {
                    return None;
                }
                let info = std::fs::symlink_metadata(&next).ok()?;
                if is_in_cloud(&info) {
                    return None;
                }
                if info.is_symlink() {
                    links += 1;
                    if links > MAX_LINKS {
                        return None;
                    }
                    left.extend(pieces(&std::fs::read_link(&next).ok()?));
                } else if left.is_empty() {
                    return info.is_file().then_some(next);
                } else if info.is_dir() {
                    real = next;
                } else {
                    return None;
                }
            }
        }
    }
    None
}

/// `C:` for a drive letter; None for a share or a device.
fn drive(prefix: std::path::PrefixComponent) -> Option<PathBuf> {
    use std::path::Prefix;
    match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Some(format!("{}:", char::from(letter)).into()),
        _ => None,
    }
}

/// `NUL`, `COM1.png` and other names that are devices in every Windows folder, and `file:stream`.
fn is_special_name(name: &OsStr) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let name = name.to_string_lossy().to_lowercase();
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let is_port = |kind: &str| stem.strip_prefix(kind).is_some_and(|n| n.chars().count() == 1);
    let is_device = matches!(stem, "con" | "prn" | "aux" | "nul" | "conin$" | "conout$");
    name.contains(':') || is_device || is_port("com") || is_port("lpt")
}

/// Whether only the name is here and reading would fetch the rest from a cloud drive.
#[cfg(target_os = "macos")]
fn is_in_cloud(info: &std::fs::Metadata) -> bool {
    const SF_DATALESS: u32 = 0x4000_0000;
    std::os::macos::fs::MetadataExt::st_flags(info) & SF_DATALESS != 0
}

#[cfg(windows)]
fn is_in_cloud(info: &std::fs::Metadata) -> bool {
    /// FILE_ATTRIBUTE_OFFLINE, RECALL_ON_OPEN and RECALL_ON_DATA_ACCESS.
    const REMOTE: u32 = 0x1000 | 0x4_0000 | 0x40_0000;
    std::os::windows::fs::MetadataExt::file_attributes(info) & REMOTE != 0
}

#[cfg(not(any(target_os = "macos", windows)))]
fn is_in_cloud(_: &std::fs::Metadata) -> bool {
    false
}

/// Whether the folder `dir`, a real path, is on a volume of this computer.
#[cfg(not(target_os = "macos"))]
pub fn is_on_local_disk(dir: &Path) -> bool {
    Volumes::read().is_local(dir)
}

/// Where each volume is mounted and whether its files are on this computer, as the system lists them
/// without asking the volumes.
#[cfg(unix)]
struct Volumes(Vec<(PathBuf, bool)>);

#[cfg(unix)]
impl Volumes {
    fn is_local(&self, path: &Path) -> bool {
        let covering = self.0.iter().filter(|(at, is_local)| is_under(path, at, !is_local));
        // Of two on the same folder the later one covers the other, and `max_by_key` takes the last.
        covering.max_by_key(|(at, _)| at.components().count()).is_some_and(|(_, is_local)| *is_local)
    }

    #[cfg(target_os = "macos")]
    fn read() -> Self {
        use std::os::unix::ffi::OsStrExt as _;
        let text =
            |chars: &[libc::c_char]| chars.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect::<Vec<u8>>();
        // `/.vol/<volume>/<file>` names any file of any volume by number, and `/System/Volumes/Data` is a
        // second way to every folder, also to a share that the list has only under its usual place.
        let mut volumes = vec![(PathBuf::from("/.vol"), false), (PathBuf::from(SYSTEM_VOLUMES), false)];
        // SAFETY: the first call only counts; the second fills at most the bytes the vector has. `statfs`
        // is plain data.
        let list = unsafe {
            let count = libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT).max(0) as usize + 8;
            let mut list: Vec<libc::statfs> = vec![std::mem::zeroed(); count];
            let size = (count * size_of::<libc::statfs>()) as libc::c_int;
            let filled = libc::getfsstat(list.as_mut_ptr(), size, libc::MNT_NOWAIT).max(0) as usize;
            list.truncate(filled);
            list
        };
        volumes.extend(list.iter().filter_map(|volume| {
            let kind = String::from_utf8_lossy(&text(&volume.f_fstypename)).into_owned();
            let is_disk = !matches!(kind.as_str(), "autofs" | "devfs") && !kind.contains("fuse");
            let place = usual_place(Path::new(OsStr::from_bytes(&text(&volume.f_mntonname))))?;
            Some((place, is_disk && volume.f_flags & libc::MNT_LOCAL as u32 != 0))
        }));
        Self(volumes)
    }

    #[cfg(not(target_os = "macos"))]
    fn read() -> Self {
        Self(parse_mounts(&std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default()))
    }
}

#[cfg(target_os = "macos")]
const SYSTEM_VOLUMES: &str = "/System/Volumes";

/// Where people and programs find what is mounted at `place`: `/home` for `/System/Volumes/Data/home`.
/// None for the system's own volumes.
#[cfg(target_os = "macos")]
fn usual_place(place: &Path) -> Option<PathBuf> {
    let Ok(inner) = place.strip_prefix(SYSTEM_VOLUMES) else {
        return Some(place.to_owned());
    };
    let rest = inner.strip_prefix("Data").ok().filter(|rest| !rest.as_os_str().is_empty())?;
    Some(Path::new("/").join(rest))
}

/// Whether `path` is `place` or below it. On macOS the disk takes other capital letters and other
/// spellings of one accented letter for the same name, so a `strict` place counts those as itself.
#[cfg(unix)]
fn is_under(path: &Path, place: &Path, strict: bool) -> bool {
    if !(cfg!(target_os = "macos") && strict) {
        return path.starts_with(place);
    }
    let mut pieces = path.components();
    place.components().all(|want| {
        pieces.next().is_some_and(|piece| {
            let (a, b) = (piece.as_os_str(), want.as_os_str());
            a.eq_ignore_ascii_case(b) || !a.is_ascii() || !b.is_ascii()
        })
    })
}

/// `/proc/self/mountinfo`: the folder is the fifth field, the kind follows a lone `-`.
#[cfg(any(all(unix, not(target_os = "macos")), all(unix, test)))]
fn parse_mounts(text: &str) -> Vec<(PathBuf, bool)> {
    const DISKS: [&str; 22] = [
        "ext2", "ext3", "ext4", "xfs", "btrfs", "zfs", "f2fs", "bcachefs", "tmpfs", "overlay", "vfat", "exfat", "ntfs",
        "ntfs3", "fuseblk", "jfs", "hfsplus", "iso9660", "udf", "squashfs", "erofs", "ecryptfs",
    ];
    const ESCAPES: [(&str, &str); 4] = [(r"\040", " "), (r"\011", "\t"), (r"\012", "\n"), (r"\134", "\\")];
    let unescape = |text: &str| ESCAPES.iter().fold(text.to_owned(), |text, (code, c)| text.replace(code, c));
    text.lines()
        .filter_map(|line| {
            let (head, tail) = line.split_once(" - ")?;
            Some((unescape(head.split(' ').nth(4)?).into(), DISKS.contains(&tail.split(' ').next()?)))
        })
        .collect()
}

#[cfg(windows)]
struct Volumes;

#[cfg(windows)]
impl Volumes {
    fn read() -> Self {
        Self
    }

    fn is_local(&self, path: &Path) -> bool {
        use std::os::windows::ffi::OsStrExt as _;
        const REMOVABLE: u32 = 2;
        const FIXED: u32 = 3;
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return false;
        };
        let root: Vec<u16> = prefix.as_os_str().encode_wide().chain([u16::from(b'\\'), 0]).collect();
        // SAFETY: `root` ends in a zero and lives for the call.
        let kind = unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) };
        matches!(kind, REMOVABLE | FIXED)
    }
}

/// Programs that show another computer or a container: what they print names files there.
/// The last two may start any of them, and macOS does not tell what they run.
const ELSEWHERE: [&str; 39] = [
    "ssh",
    "slogin",
    "sshpass",
    "autossh",
    "mosh",
    "mosh-client",
    "et",
    "telnet",
    "rlogin",
    "rsh",
    "docker",
    "com.docker.cli",
    "podman",
    "nerdctl",
    "container",
    "kubectl",
    "oc",
    "lxc",
    "incus",
    "machinectl",
    "systemd-nspawn",
    "nsenter",
    "chroot",
    "distrobox",
    "toolbox",
    "flatpak-spawn",
    "lima",
    "limactl",
    "colima",
    "orb",
    "orbctl",
    "multipass",
    "vagrant",
    "devcontainer",
    "wsl",
    "adb",
    "session-manager-plugin",
    "sudo",
    "doas",
];
/// Programs that show terminals of their own, with folders and programs cozzle cannot see.
const MULTIPLEXERS: [&str; 6] = ["tmux", "screen", "zellij", "byobu", "dtach", "abduco"];

pub fn is_elsewhere(name: &str) -> bool {
    /// Linux keeps no more of a program's name.
    const KEPT: usize = 15;
    let name = program(name);
    ELSEWHERE.iter().any(|known| *known == name || name.len() == KEPT && known.starts_with(&name))
}

pub fn is_multiplexer(name: &str) -> bool {
    MULTIPLEXERS.contains(&program(name).as_str())
}

fn program(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name).trim_start_matches('-').to_lowercase();
    name.strip_suffix(".exe").map(str::to_owned).unwrap_or(name)
}

/// Whether a program started together with `pid` is elsewhere: a script that runs `ssh`. Slow work.
#[cfg(unix)]
pub fn is_group_elsewhere(pid: u32) -> bool {
    // SAFETY: getpgid only reads the process table.
    let group = unsafe { libc::getpgid(pid as libc::pid_t) };
    let Ok(list) = crate::background::command("/bin/ps").args(["-A", "-o", "pgid=,comm="]).output() else {
        return true;
    };
    String::from_utf8_lossy(&list.stdout).lines().any(|line| {
        let Some((id, name)) = line.trim_start().split_once(' ') else {
            return false;
        };
        id.parse() == Ok(group) && (is_elsewhere(name.trim()) || is_multiplexer(name.trim()))
    })
}

/// Windows already names the newest program of the terminal as the one in front.
#[cfg(not(unix))]
pub fn is_group_elsewhere(_: u32) -> bool {
    false
}

#[cfg(test)]
pub mod tests {
    use super::super::term_link::tests::row;
    use super::*;

    const COLUMNS: u16 = 60;

    /// What is read at the first place `needle` shows, with lines of 60 columns.
    fn texts(rows: &[Arc<TerminalRow>], needle: &str) -> Vec<String> {
        let (index, at) = rows
            .iter()
            .enumerate()
            .find_map(|(i, r)| Some((i, r.text.find(needle)?)))
            .unwrap_or_else(|| panic!("{needle} is shown"));
        let column = rows[index].cells.iter().find(|c| !c.spacer && c.text.start == at).expect("a cell").column;
        super::at(rows, index, column, COLUMNS).into_iter().map(|r| r.text).collect()
    }

    fn reads(line: &str, needle: &str, path: &str) {
        let found = texts(&[row(line, false)], needle);
        assert!(found.iter().any(|t| t == path), "{line}: {found:?}");
    }

    #[test]
    fn a_path_is_found_in_the_ways_programs_print_it() {
        reads("saved /tmp/shot.png.", "shot", "/tmp/shot.png");
        reads("⏺ Read(out/shot.png)", "out", "out/shot.png");
        reads("see ~/Pictures/a.JPG:12:3, ok", "Pic", "~/Pictures/a.JPG");
        reads("\"/tmp/my shot.png\" done", "my", "/tmp/my shot.png");
        reads(r"open /tmp/my\ shot.png now", "shot", r"/tmp/my\ shot.png");
        reads("/Users/me/My Pictures/one two.webp", "two", "/Users/me/My Pictures/one two.webp");
        reads("/Users/me/My Pictures/one two.webp", "Users", "/Users/me/My Pictures/one two.webp");
        reads("저장: 그림/화면 사진.png을 봤어요", "사진", "그림/화면 사진.png");
        reads("file:///tmp/%EA%B0%80.png", "tmp", "file:///tmp/%EA%B0%80.png");
        reads("--out=build/a.svg", "a.svg", "build/a.svg");
        reads("@docs/a.gif", "docs", "docs/a.gif");
        reads("shot (1).png", "1", "shot (1).png");
        reads(r"C:\work\a b.png", "work", r"C:\work\a b.png");
        assert_eq!(texts(&[row("cp /tmp/a.png /tmp/b.png", false)], "b.png"), ["/tmp/b.png"]);
    }

    #[test]
    fn other_text_is_no_image_path() {
        for (line, needle) in [
            ("https://example.com/a.png", "example"),
            ("https://example.com/?f=/tmp/a.png", "tmp"),
            ("notes.txt and a.png.zip", "a.png"),
            ("a.png-old a.pngx src/app.rs", "a.png"),
            ("a.png then words", "words"),
            ("a.png  b", " "),
        ] {
            assert_eq!(texts(&[row(line, false)], needle), [""; 0], "{line}");
        }
        assert!(super::at(&[], 0, 0, COLUMNS).is_empty());
        assert!(super::at(&[row("a.png", false)], 3, 0, COLUMNS).is_empty());
    }

    #[test]
    fn a_path_over_two_lines_is_whole() {
        // The terminal wrapped it.
        let rows = [row(&format!("{} /tmp/some", "x".repeat(50)), true), row("where/a.png end", false)];
        for needle in ["some", "where"] {
            assert!(texts(&rows, needle).contains(&"/tmp/somewhere/a.png".to_owned()), "{needle}");
        }
        // The program broke the line itself and indented the rest, inside a name and at a space.
        let long = format!("/Users/me/{}", "d".repeat(44));
        let rows = [row(&format!("  {long}"), false), row("     eep/a.png)", false)];
        for needle in ["Users", "eep"] {
            let found = super::at(&rows, usize::from(needle == "eep"), 12 - 5 * u16::from(needle == "eep"), COLUMNS);
            let whole =
                found.iter().find(|r| r.text == format!("{long}eep/a.png")).unwrap_or_else(|| panic!("{found:?}"));
            assert_eq!(whole.parts, [(0, 2, 56), (1, 5, 14)]);
        }
        let rows = [row(&format!("{long} my"), false), row("  first picture.png", false)];
        assert!(texts(&rows, "first").contains(&format!("{long} my first picture.png")));
        // A short line ends where it ends.
        let rows = [row("cat /tmp", false), row("a.png", false)];
        assert_eq!(texts(&rows, "a.png"), ["a.png"]);
    }

    #[test]
    fn a_marked_link_counts_for_what_it_opens() {
        let linked = |uri: &str| {
            let mut r = (*row("shot.png", false)).clone();
            let mut cells = r.cells.to_vec();
            cells.iter_mut().for_each(|c| c.hyperlink = Some(uri.into()));
            r.cells = cells.into();
            super::at(&[Arc::new(r)], 0, 2, COLUMNS).into_iter().map(|r| r.text).collect::<Vec<_>>()
        };
        assert_eq!(linked("file:///tmp/real.png"), ["file:///tmp/real.png"]);
        assert!(linked("https://example.com/shot.png").is_empty());
        assert!(linked("file:///tmp/notes.txt").is_empty());
    }

    #[test]
    fn text_names_a_place_on_this_computer_or_none() {
        let (cwd, home) = (std::env::temp_dir(), std::env::temp_dir().join("home"));
        let path = |text: &str| to_path(text, &cwd, Some(&home));
        assert_eq!(path("a/가.png"), Some(cwd.join("a/가.png")));
        assert_eq!(path("~/a.png"), Some(home.join("a.png")));
        for share in [
            "//server/a.png",
            r"\\server\share\a.png",
            r"\\\\server\a.png",
            "file://server/a.png",
            "file:////server/a.png",
        ] {
            assert_eq!(path(share), None, "{share}");
        }
        assert_eq!(path("a\u{7}.png"), None);
        assert_eq!(path("file:///tmp/%00.png"), None);
        assert_eq!(path("file:///tmp/%zz.png"), None);
        assert_eq!(path(&"a".repeat(MAX_PATH + 1)), None);
        if cfg!(unix) {
            assert_eq!(path(r"/tmp/my\ shot\(1\).png"), Some("/tmp/my shot(1).png".into()));
            assert_eq!(path("file:///tmp/%EA%B0%80%20b.png"), Some("/tmp/가 b.png".into()));
            assert_eq!(path("file://localhost/tmp/a.png"), Some("/tmp/a.png".into()));
        } else {
            assert_eq!(path("file:///C:/a.png"), Some("C:/a.png".into()));
        }
    }

    #[test]
    fn only_regular_files_are_given_out() {
        let dir = dunce::canonicalize(std::env::temp_dir())
            .expect("exists")
            .join(format!("cozzle-path-{}", crate::ipc::token()));
        std::fs::create_dir_all(dir.join("folder.png")).expect("temp dir is writable");
        std::fs::write(dir.join("가.png"), "x").expect("temp dir is writable");
        assert_eq!(local_file(&dir.join("folder.png/../가.png")), Some(dir.join("가.png")));
        assert_eq!(local_file(&dir.join("folder.png")), None);
        assert_eq!(local_file(&dir.join("gone.png")), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink("가.png", dir.join("link.png")).expect("links work");
            symlink("loop.png", dir.join("loop.png")).expect("links work");
            symlink("/dev/zero", dir.join("zero.png")).expect("links work");
            assert_eq!(local_file(&dir.join("link.png")), Some(dir.join("가.png")), "a link shows its target");
            assert_eq!(local_file(&dir.join("loop.png")), None);
            assert_eq!(local_file(&dir.join("zero.png")), None);
            let pipe = dir.join("pipe.png");
            let made = std::process::Command::new("mkfifo").arg(&pipe).status();
            assert!(made.is_ok_and(|s| s.success()));
            assert_eq!(local_file(&pipe), None);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn shares_and_automounts_are_never_touched() {
        let mounts = "22 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
            30 22 0:40 / /mnt/my\\040share rw shared:1 - nfs4 server:/x rw\n\
            31 22 0:41 / /net rw - autofs auto rw\n\
            32 22 0:42 / /home/me/s rw - fuse.sshfs box:/ rw\n\
            33 22 0:43 / /proc rw - proc proc rw\n";
        let volumes = Volumes(parse_mounts(mounts));
        assert!(volumes.is_local(Path::new("/home/me/a.png")) && volumes.is_local(Path::new("/mnt/a.png")));
        for path in ["/mnt/my share/a.png", "/net", "/net/server/a.png", "/home/me/s/a.png", "/proc/self/fd/1"] {
            assert!(!volumes.is_local(Path::new(path)), "{path}");
        }
        assert!(!Volumes(Vec::new()).is_local(Path::new("/a.png")), "an unreadable list allows nothing");
        if cfg!(target_os = "macos") {
            let volumes = Volumes(vec![("/".into(), true), ("/Volumes/공유".into(), false), ("/net".into(), false)]);
            // The same name with its letters taken apart.
            assert!(!volumes.is_local(Path::new("/volumes/\u{1100}\u{1169}\u{11bc}\u{110b}\u{1172}/a.png")));
            assert!(!volumes.is_local(Path::new("/NET/server/a.png")));
            assert!(!Volumes::read().is_local(Path::new("/dev/zero")));
            assert!(!Volumes::read().is_local(Path::new("/.vol/1/2/a.png")));
        }
    }

    #[test]
    fn programs_that_run_elsewhere_are_known_by_name() {
        for name in ["ssh", "/usr/bin/ssh", "Docker", "wsl.exe", "kubectl"] {
            assert!(is_elsewhere(name), "{name}");
        }
        assert!(is_multiplexer("tmux") && !is_elsewhere("tmux"));
        for name in ["zsh", "-zsh", "claude", "node", "sshd", "vim"] {
            assert!(!is_elsewhere(name) && !is_multiplexer(name), "{name}");
        }
    }

    proptest::proptest! {
        #[test]
        fn any_screen_is_read_without_a_panic(a in ".{0,70}", b in "[ a/.png│:가]{0,70}", at in 0u16..90, wrapped: bool) {
            for index in 0..3 {
                let _ = super::at(&[row(&a, wrapped), row(&b, false), row("x.png", false)], index, at, COLUMNS);
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_second_way_to_a_share_is_no_local_place() {
        let place = |text: &str| usual_place(Path::new(text));
        assert_eq!(place("/Volumes/share"), Some("/Volumes/share".into()));
        assert_eq!(place("/System/Volumes/Data/home"), Some("/home".into()));
        assert_eq!(place("/System/Volumes/Data"), None);
        let volumes = Volumes::read();
        assert!(volumes.is_local(Path::new("/Users/a.png")));
        for text in ["/System/Volumes/Data/Volumes/share/a.png", "/system/volumes/data/Users/a.png", "/.vol/1/2"] {
            assert!(!volumes.is_local(Path::new(text)), "{text}");
        }
    }

    #[test]
    fn a_cut_program_name_is_known() {
        assert!(is_elsewhere("session-manager") && is_elsewhere("/usr/bin/ssh") && is_elsewhere("ssh.exe"));
        assert!(is_elsewhere("sudo"), "it may run any of them");
        assert!(!is_elsewhere("ssh-agent") && !is_elsewhere("session"));
    }

    proptest::proptest! {
        /// Anyone can write terminal output: no text breaks the search, and no path depends on cozzle's
        /// own folder.
        #[test]
        fn any_text_is_safe(text in "[a가é/~.:()\"'\\\\@= %-]{0,60}(\\.png)?[a가 ):1]{0,6}", column in 0u16..80) {
            let rows = [row(&text, true), row("b.png c", false)];
            for index in 0..2 {
                let found = super::at(&rows, index, column, 80);
                proptest::prop_assert!(found.len() <= MAX_READINGS);
                for reading in found {
                    let path = to_path(&reading.text, &std::env::temp_dir(), None);
                    proptest::prop_assert!(path.is_none_or(|path| path.is_absolute()));
                }
            }
            let _ = to_path(&text, &std::env::temp_dir(), None);
        }
    }
}
