//! Which process is at the other end of the sign-in socket, from the kernel and never from what the
//! process says (`ssh_auth`).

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
    let mut at = proc(pid)?;
    // A loop of reused numbers ends here too.
    for _ in 0..8 {
        if at.ppid == std::process::id() {
            return Some(at);
        }
        at = parent(at)?;
    }
    None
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
struct Open(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Open {
    fn new(pid: u32) -> Option<Self> {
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
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::GetProcessTimes;
    let process = Open::new(pid)?;
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let [mut start, mut end, mut kernel, mut user] = [zero; 4];
    // SAFETY: an open process and room for the four times.
    let got = unsafe { GetProcessTimes(process.0, &raw mut start, &raw mut end, &raw mut kernel, &raw mut user) };
    if got == 0 {
        return None;
    }
    let mut ppid = None;
    // SAFETY: the snapshot is checked and closed here; the entry's size is set as the API asks.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
            return None;
        }
        let mut entry =
            PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &raw mut entry) != 0;
        while more && ppid.is_none() {
            ppid = (entry.th32ProcessID == pid).then_some(entry.th32ParentProcessID);
            more = Process32NextW(snapshot, &raw mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    let start = (u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime);
    Some(Proc { pid, ppid: ppid?, start })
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
    }

    #[test]
    fn reads_a_stat_line() {
        let stat = "42 (a) b) S 7 1 1 0 -1 4 5 6 7 8 9 10 11 12 13 14 15 0 9911 1 2";
        let got = parse_stat(42, stat).unwrap();
        assert_eq!((got.ppid, got.start), (7, 9911));
    }
}
