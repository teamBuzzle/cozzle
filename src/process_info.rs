//! What the system tells about a running process.

/// 프로세스의 (이름, 인자, 작업 폴더).
#[cfg(target_os = "linux")]
pub fn describe(pid: i32) -> Option<(String, Vec<String>, Option<String>)> {
    let proc = std::path::PathBuf::from(format!("/proc/{pid}"));
    let name = std::fs::read_to_string(proc.join("comm"))
        .ok()?
        .trim()
        .to_owned();
    let argv = std::fs::read(proc.join("cmdline"))
        .unwrap_or_default()
        .split(|b| *b == 0)
        .filter(|a| !a.is_empty())
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    let cwd = std::fs::read_link(proc.join("cwd"))
        .ok()
        .map(|p| p.to_string_lossy().into_owned());
    Some((name, argv, cwd))
}

/// 프로세스의 (이름, 인자, 작업 폴더).
#[cfg(target_os = "macos")]
pub fn describe(pid: i32) -> Option<(String, Vec<String>, Option<String>)> {
    use std::ffi::CStr;
    // SAFETY: 크기를 맞춘 버퍼만 넘기고 돌려받은 길이 안에서만 읽는다.
    unsafe {
        let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        let n = libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32);
        if n <= 0 {
            return None;
        }
        let path = String::from_utf8_lossy(&path[..n as usize]).into_owned();
        let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
        let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
        let mut len: libc::size_t = 0;
        let mut argv = Vec::new();
        if libc::sysctl(
            mib.as_mut_ptr(),
            3,
            std::ptr::null_mut(),
            &mut len,
            std::ptr::null_mut(),
            0,
        ) == 0
        {
            let mut buf = vec![0u8; len];
            if libc::sysctl(
                mib.as_mut_ptr(),
                3,
                buf.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            ) == 0
                && len >= 4
            {
                buf.truncate(len);
                let argc = i32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]).max(0) as usize;
                let rest = &buf[4..];
                // 실행 경로, 채움 0들, 그다음 인자들.
                let start = rest.iter().position(|b| *b == 0).unwrap_or(rest.len());
                let rest = &rest[start..];
                let start = rest.iter().position(|b| *b != 0).unwrap_or(rest.len());
                argv = rest[start..]
                    .split(|b| *b == 0)
                    .take(argc)
                    .map(|a| String::from_utf8_lossy(a).into_owned())
                    .collect();
            }
        }
        let mut info: libc::proc_vnodepathinfo = std::mem::zeroed();
        let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as i32;
        let got = libc::proc_pidinfo(
            pid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            (&raw mut info).cast(),
            size,
        );
        let cwd = (got == size).then(|| {
            CStr::from_ptr(info.pvi_cdir.vip_path.as_ptr().cast())
                .to_string_lossy()
                .into_owned()
        });
        Some((name, argv, cwd))
    }
}

/// Windows does not tell them.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn describe(_pid: i32) -> Option<(String, Vec<String>, Option<String>)> {
    None
}

/// The process that started `pid`.
#[cfg(target_os = "linux")]
pub fn parent(pid: i32) -> Option<u32> {
    stat_field(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?, 1)
}

/// Number `at` after the name in `pid (name) state ppid pgrp session tty tpgid …`; the name can hold
/// spaces and parentheses.
#[cfg(any(target_os = "linux", test))]
fn stat_field(stat: &str, at: usize) -> Option<u32> {
    stat.rsplit_once(')')?.1.split_whitespace().nth(at)?.parse().ok()
}

/// Whether `pid` is the only process in its terminal's foreground group now.
#[cfg(target_os = "linux")]
pub fn alone_in_front(pid: u32) -> bool {
    let stat = |pid: &str| std::fs::read_to_string(format!("/proc/{pid}/stat")).ok();
    if stat(&pid.to_string()).and_then(|s| stat_field(&s, 5)) != Some(pid) {
        return false;
    }
    let Ok(all) = std::fs::read_dir("/proc") else {
        return false;
    };
    let names = all.flatten().filter_map(|e| e.file_name().into_string().ok());
    let group: Vec<_> = names
        .filter(|name| name.bytes().all(|b| b.is_ascii_digit()))
        .filter(|name| stat(name).and_then(|s| stat_field(&s, 2)) == Some(pid))
        .collect();
    group == [pid.to_string()]
}

/// Whether `pid` is the only process in its terminal's foreground group now.
#[cfg(target_os = "macos")]
pub fn alone_in_front(pid: u32) -> bool {
    const PGRP_ONLY: u32 = 2;
    let Ok(id) = i32::try_from(pid) else {
        return false;
    };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    let mut group = [0_i32; 8];
    // SAFETY: each buffer is as long as the size passed, and `info` is read only when it was filled.
    let (front, bytes) = unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let got = libc::proc_pidinfo(id, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size);
        let bytes = std::mem::size_of_val(&group) as i32;
        ((got == size).then_some(info.e_tpgid), libc::proc_listpids(PGRP_ONLY, pid, group.as_mut_ptr().cast(), bytes))
    };
    let count = usize::try_from(bytes).unwrap_or_default() / std::mem::size_of::<i32>();
    front == Some(pid) && group.iter().take(count).filter(|p| **p != 0).eq([&id])
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn alone_in_front(_pid: u32) -> bool {
    false
}

/// The process that started `pid`. `login` belongs to root, so this asks for the short form, which is open
/// for every process.
#[cfg(target_os = "macos")]
pub fn parent(pid: i32) -> Option<u32> {
    const SHORT_BSD_INFO: i32 = 13;
    // proc_bsdshortinfo: pid, parent pid, then 56 bytes of other fields.
    let mut info = [0_u32; 16];
    let size = i32::try_from(std::mem::size_of_val(&info)).ok()?;
    // SAFETY: the buffer is as long as the size passed, and is read only when it was filled.
    let got = unsafe { libc::proc_pidinfo(pid, SHORT_BSD_INFO, 0, info.as_mut_ptr().cast(), size) };
    (got == size && u32::try_from(pid).is_ok_and(|pid| info[0] == pid)).then_some(info[1])
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn parent(_pid: i32) -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn describes_a_running_process() {
        let me = i32::try_from(std::process::id()).unwrap();
        let (name, argv, cwd) = describe(me).unwrap();
        let exe = std::env::current_exe().unwrap();
        let file = exe.file_name().unwrap().to_string_lossy();
        // Linux keeps 15 bytes of the name.
        assert!(file.starts_with(&name), "{name} / {file}");
        assert!(!argv.is_empty());
        let cwd = std::fs::canonicalize(cwd.unwrap()).unwrap();
        assert_eq!(cwd, std::fs::canonicalize(std::env::current_dir().unwrap()).unwrap());
        assert_eq!(describe(-1), None);
    }

    #[test]
    fn reads_the_parent_after_a_name_with_spaces() {
        let stat = "7 (a) b (c) S 42 8 7 0 9 4194304";
        assert_eq!([1, 2, 5].map(|at| stat_field(stat, at)), [Some(42), Some(8), Some(9)]);
        assert_eq!(stat_field("7 (a) S 42 8 7 0 -1", 5), None, "no terminal");
        assert_eq!(stat_field("7 (a", 1), None);
    }

    /// A shell in a pseudo terminal, with and without another program in its group.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_shell_is_alone_in_front_only_without_company() {
        use portable_pty::{CommandBuilder, PtySize, native_pty_system};
        let alone = |script: &str, expected: bool| {
            let pty = native_pty_system().openpty(PtySize::default()).unwrap();
            let mut command = CommandBuilder::new("/bin/sh");
            command.args(["-c", script]);
            let mut child = pty.slave.spawn_command(command).unwrap();
            let pid = child.process_id().unwrap();
            let start = std::time::Instant::now();
            while alone_in_front(pid) != expected && start.elapsed().as_secs() < 20 {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let got = alone_in_front(pid);
            child.kill().unwrap();
            child.wait().unwrap();
            got
        };
        assert!(alone("read line; exit", true));
        assert!(!alone("sleep 30 & read line; exit", false));
        assert!(!alone_in_front(u32::MAX));
    }

    #[test]
    fn finds_the_parent_of_a_running_process() {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        assert_eq!(parent(i32::try_from(std::process::id()).unwrap()), Some(std::os::unix::process::parent_id()));
        assert_eq!(parent(-1), None);
    }
}
