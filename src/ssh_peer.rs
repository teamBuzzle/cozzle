//! Which process is at the other end of the sign-in socket, from the kernel and never from what the
//! process says (`ssh_auth`).

#[cfg(any(windows, test))]
use std::collections::HashMap;
use std::path::PathBuf;

use crate::pty_proto::UnixStream;

/// A running process. A pid alone may be reused; with its start time it names one process.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    pub start: u64,
}

/// The process that started `child`. Windows keeps the number of a parent that ended, which another
/// process may have by now; that one started later.
pub fn parent(child: Proc) -> Option<Proc> {
    proc(child.ppid).filter(|p| p.start <= child.start)
}

/// The process the app itself started that `pid` is or descends from. On Windows a terminal names its
/// newest process, which may already be one that ssh or sftp started.
#[cfg(windows)]
pub fn started_by_app(pid: u32) -> Option<Proc> {
    app_child(pid, proc(std::process::id())?, &parents(), proc)
}

/// The child of `app` from which the numbers in `parents` (process to parent) lead down to `pid`. The terminal
/// goes by these numbers alone: when its program got the number of a parent that ended before, it takes that
/// parent's children for the program's. So this goes back up by the numbers, too. When what started the app had
/// that number, they pass other children of the app as well, and the terminal just started the newest. Its start
/// time, which `look` reads, tells that it really is the app's.
#[cfg(any(windows, test))]
fn app_child(pid: u32, app: Proc, parents: &HashMap<u32, u32>, look: impl Fn(u32) -> Option<Proc>) -> Option<Proc> {
    let mut path = Vec::new();
    let mut at = pid;
    // Reused numbers can lead in a circle.
    while let Some(parent) = parents.get(&at).filter(|_| !path.contains(&at)) {
        path.push(at);
        at = *parent;
    }
    let children = path.into_iter().filter(|pid| parents[pid] == app.pid).filter_map(look);
    children.filter(|p| p.ppid == app.pid && app.start < p.start).max_by_key(|p| p.start)
}

/// The process `pid`, if the app itself started it.
#[cfg(not(windows))]
pub fn started_by_app(pid: u32) -> Option<Proc> {
    proc(pid).filter(|p| p.ppid == std::process::id())
}

/// The process at the other end of the socket, from the kernel.
pub fn peer_pid(stream: &UnixStream) -> Option<u32> {
    #[cfg(target_os = "linux")]
    // SAFETY: an open socket and room for the value.
    unsafe {
        use std::os::fd::AsRawFd as _;
        let mut cred: libc::ucred = std::mem::zeroed();
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        let got = libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut cred).cast(),
            &mut len,
        );
        (got == 0).then_some(cred.pid).and_then(|p| u32::try_from(p).ok())
    }
    #[cfg(target_os = "macos")]
    // SAFETY: an open socket and room for the value.
    unsafe {
        use std::os::fd::AsRawFd as _;
        let mut pid: libc::pid_t = 0;
        let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
        let got = libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            (&raw mut pid).cast(),
            &mut len,
        );
        (got == 0).then_some(pid).and_then(|p| u32::try_from(p).ok())
    }
    #[cfg(windows)]
    // SAFETY: an open socket and room for the value.
    unsafe {
        use std::os::windows::io::AsRawSocket as _;
        use windows_sys::Win32::Networking::WinSock::{SOCKET, WSAIoctl};
        /// `SIO_AF_UNIX_GETPEERPID` of `afunix.h`.
        const GET_PEER_PID: u32 = 0x5800_0100;
        let (mut pid, mut got) = (0u32, 0u32);
        let failed = WSAIoctl(
            stream.as_raw_socket() as SOCKET,
            GET_PEER_PID,
            std::ptr::null(),
            0,
            (&raw mut pid).cast(),
            std::mem::size_of::<u32>() as u32,
            &raw mut got,
            std::ptr::null_mut(),
            None,
        );
        (failed == 0 && pid != 0).then_some(pid)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = stream;
        None
    }
}

#[cfg(target_os = "linux")]
pub fn proc(pid: u32) -> Option<Proc> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    parse_stat(pid, &text)
}

/// Parent (4th field) and start time (22nd) of `/proc/<pid>/stat`. The name before them may hold
/// spaces and parentheses.
#[cfg(any(target_os = "linux", test))]
fn parse_stat(pid: u32, text: &str) -> Option<Proc> {
    let fields: Vec<&str> = text.rsplit_once(')')?.1.split_whitespace().collect();
    Some(Proc {
        pid,
        ppid: fields.get(1)?.parse().ok()?,
        start: fields.get(19)?.parse().ok()?,
    })
}

#[cfg(target_os = "linux")]
pub fn exe(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

#[cfg(target_os = "macos")]
pub fn proc(pid: u32) -> Option<Proc> {
    // SAFETY: a zeroed buffer of the size the call is told.
    let info = unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
        let got = libc::proc_pidinfo(
            i32::try_from(pid).ok()?,
            libc::PROC_PIDTBSDINFO,
            0,
            (&raw mut info).cast(),
            size,
        );
        (got == size).then_some(info)?
    };
    Some(Proc {
        pid,
        ppid: info.pbi_ppid,
        start: info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
    })
}

#[cfg(target_os = "macos")]
pub fn exe(pid: u32) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt as _;
    let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer is as long as the call is told.
    let n = unsafe { libc::proc_pidpath(i32::try_from(pid).ok()?, path.as_mut_ptr().cast(), path.len() as u32) };
    path.truncate(usize::try_from(n).ok().filter(|n| *n > 0)?);
    std::fs::canonicalize(std::ffi::OsString::from_vec(path)).ok()
}

/// An open process. While it is open, Windows gives its number to no other process.
#[cfg(windows)]
pub struct Open(pub windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Open {
    pub fn new(pid: u32) -> Option<Self> {
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        // SAFETY: plain values; the handle is checked here and closed in `drop`.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!handle.is_null()).then_some(Self(handle))
    }
}

#[cfg(windows)]
impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: `new` opened it and nothing else closes it.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

#[cfg(windows)]
pub fn proc(pid: u32) -> Option<Proc> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetProcessTimes;
    let process = Open::new(pid)?;
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let [mut start, mut end, mut kernel, mut user] = [zero; 4];
    // SAFETY: an open process and room for the four times.
    let got = unsafe { GetProcessTimes(process.0, &raw mut start, &raw mut end, &raw mut kernel, &raw mut user) };
    if got == 0 {
        return None;
    }
    let ppid = *parents().get(&pid)?;
    let start = (u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime);
    Some(Proc { pid, ppid, start })
}

/// The parent's number of every process. Also of those the user may not open.
#[cfg(windows)]
fn parents() -> HashMap<u32, u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    let mut parents = HashMap::new();
    // SAFETY: the snapshot is checked and closed here; the entry's size is set as the API asks.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
            return parents;
        }
        let mut entry =
            PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &raw mut entry) != 0;
        while more {
            parents.insert(entry.th32ProcessID, entry.th32ParentProcessID);
            more = Process32NextW(snapshot, &raw mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    parents
}

#[cfg(windows)]
pub fn exe(pid: u32) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt as _;
    use windows_sys::Win32::System::Threading::{PROCESS_NAME_WIN32, QueryFullProcessImageNameW};
    let process = Open::new(pid)?;
    let mut path = vec![0u16; 32 * 1024];
    let mut len = path.len() as u32;
    // SAFETY: the buffer is as long as the call is told.
    let got = unsafe { QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, path.as_mut_ptr(), &raw mut len) };
    path.truncate(if got == 0 { 0 } else { len as usize });
    std::fs::canonicalize(std::ffi::OsString::from_wide(&path)).ok()
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub fn proc(_: u32) -> Option<Proc> {
    None
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub fn exe(_: u32) -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processes_are_told_apart() {
        let me = proc(std::process::id()).unwrap();
        assert_eq!(proc(std::process::id()), Some(me));
        let own = std::env::current_exe().and_then(std::fs::canonicalize).unwrap();
        assert_eq!(exe(me.pid), Some(own));
        // This test was not started by itself.
        assert_eq!(started_by_app(me.pid), None);
        assert!(parent(me).is_none_or(|p| p.pid == me.ppid && p.start <= me.start));
    }

    /// A program that the app started, waiting for input, is found by its number.
    #[test]
    fn a_running_child_is_the_apps() {
        let mut child = crate::background::command(if cfg!(windows) { "cmd" } else { "cat" })
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let found = started_by_app(child.id());
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(found.map(|p| (p.pid, p.ppid)), Some((child.id(), std::process::id())));
    }

    const fn process(pid: u32, ppid: u32, start: u64) -> Proc {
        Proc { pid, ppid, start }
    }
    const APP: Proc = process(100, 1, 50);
    const SSH: Proc = process(500, 100, 900);
    const HELPER: Proc = process(600, 500, 901);

    /// `app_child` in a process table whose first row is the app.
    fn child_in(named: u32, table: &[Proc]) -> Option<Proc> {
        let parents = table.iter().map(|p| (p.pid, p.ppid)).collect();
        // Another user's process has a row, but its start time can't be read.
        app_child(named, table[0], &parents, |pid| table.iter().find(|p| p.pid == pid && p.start > 0).copied())
    }

    /// The cases with another answer than `want`.
    fn wrong<'a>(want: Option<Proc>, cases: &[(&'a str, u32, Vec<Proc>)]) -> Vec<(&'a str, Option<Proc>)> {
        let found = cases.iter().map(|(what, named, table)| (*what, child_in(*named, table)));
        found.filter(|(_, found)| *found != want).collect()
    }

    /// `named` is the process the terminal takes for its newest: the deepest one below ssh, by the numbers.
    #[test]
    fn ssh_is_found_when_its_number_was_used_before() {
        // Its parent had ssh's number and ended.
        let (old, below_old) = (process(300, 500, 20), process(301, 300, 21));
        // What started the app had ssh's number and ended. Another tab runs a shell.
        let (app, shell) = (process(100, 500, 50), process(400, 100, 60));
        let cases = [
            ("a new number", 500, vec![APP, SSH]),
            ("a new number, the helper runs", 600, vec![APP, SSH, HELPER]),
            ("an old process below", 301, vec![APP, old, below_old, SSH]),
            ("an old process below, the helper runs", 301, vec![APP, old, below_old, SSH, HELPER]),
            ("the app below", 400, vec![app, shell, SSH]),
            ("the app below, the helper runs", 400, vec![app, shell, SSH, HELPER]),
            ("another user's process below", 301, vec![APP, process(300, 500, 0), process(301, 300, 0), SSH]),
        ];
        let wrong = wrong(Some(SSH), &cases);
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Only what the app started may get a secret.
    #[test]
    fn a_process_the_app_did_not_start_is_never_its_child() {
        // Its parent had the app's number and ended before the app started.
        let (older, below_older) = (process(700, 100, 10), process(701, 700, 11));
        let cases = [
            ("the app itself", 100, vec![APP, SSH]),
            ("somebody else's", 700, vec![APP, SSH, process(700, 1, 60)]),
            ("older than the app", 700, vec![APP, SSH, older]),
            ("below one older than the app", 701, vec![APP, SSH, older, below_older]),
            ("as old as the app", 700, vec![APP, SSH, process(700, 100, 50)]),
            ("no start time", 700, vec![APP, SSH, process(700, 100, 0)]),
            ("what started the app", 1, vec![APP, SSH, process(1, 0, 5)]),
            ("beside the app", 700, vec![APP, SSH, process(1, 0, 5), process(700, 1, 60)]),
            ("ended", 700, vec![APP, SSH]),
            ("a circle", 700, vec![APP, SSH, process(700, 701, 60), process(701, 700, 61)]),
        ];
        let wrong = wrong(None, &cases);
        assert!(wrong.is_empty(), "{wrong:#?}");
        // Another tab's program with the number of what started the app is not the one just started.
        let (app, other) = (process(100, 400, 50), process(400, 100, 60));
        assert_eq!(child_in(500, &[app, other, SSH]), Some(SSH));
    }

    /// The listening side learns who connected, here this process itself.
    #[test]
    fn the_kernel_names_the_peer() {
        let path = std::env::temp_dir().join(format!("cz-peer-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let listener = crate::pty_proto::UnixListener::bind(&path).unwrap();
        let client = UnixStream::connect(&path).unwrap();
        let (server, _) = listener.accept().unwrap();
        assert_eq!(peer_pid(&server), Some(std::process::id()));
        drop((client, server, listener));
        let _ = std::fs::remove_file(&path);
    }

    proptest::proptest! {
        #[test]
        fn outside_text_never_panics(text in "[a-z0-9()@ \\n]{0,60}", number in 0u32..9) {
            parse_stat(number, &text);
            parse_stat(number, &format!("1 (x) {text}"));
        }

        /// However the numbers were used before: what is found is a child that the app started, on the way up from
        /// `named`, and nothing is found only when there is none.
        #[test]
        fn only_a_child_of_the_app_is_found(rows in proptest::collection::vec((0u32..12, 0u64..9), 12), named in 0u32..12) {
            let table: Vec<Proc> = (0u32..).zip(&rows).map(|(pid, &(ppid, start))| process(pid, ppid, start)).collect();
            let app = table[0];
            // As many steps as there are processes reach every one on the way.
            let way: Vec<Proc> = std::iter::successors(Some(table[named as usize]), |p| Some(table[p.ppid as usize])).take(12).collect();
            let is_child = |p: &Proc| p.ppid == app.pid && p.start > app.start;
            match child_in(named, &table) {
                Some(found) => assert!(is_child(&found) && way.contains(&found), "{found:?} in {table:?}"),
                None => assert!(!way.iter().any(is_child), "{table:?}"),
            }
        }
    }

    #[test]
    fn reads_a_stat_line() {
        let stat = "42 (a) b) S 7 1 1 0 -1 4 5 6 7 8 9 10 11 12 13 14 15 0 9911 1 2";
        let got = parse_stat(42, stat).unwrap();
        assert_eq!((got.ppid, got.start), (7, 9911));
    }
}
