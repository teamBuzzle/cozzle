//! The agent that sent a `cozzle` command or hook, on Windows.
//!
//! Windows does not tell which program is in front of a terminal, so there the agent is found from the process that
//! asks, which the system names for its connection: the agent it descends from, below the shell of a tab. Only what
//! answers instead of the user (`approval`) reads it. The tabs themselves do not know their agent there.

#[cfg(any(windows, test))]
use std::collections::HashMap;

#[cfg(windows)]
use crate::ssh_peer::Open;

/// An agent and the tab whose shell it runs below.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sender {
    pub tab: usize,
    /// Its `agent_cli` id and its process.
    pub agent: (&'static str, u32),
}

/// A row of the process table: the number of what started the process, and its name.
#[cfg(any(windows, test))]
type Table = HashMap<u32, (u32, String)>;

/// Who sent what came over the local connection `stream`. None: not an agent, or not surely the one of its terminal.
#[cfg(windows)]
pub fn of(stream: &std::net::TcpStream) -> Option<Sender> {
    let pid = tcp_peer_pid(stream)?;
    find(pid, &crate::shell_front::roots(), &processes(), started)
}

/// The agent next to `pid` that it descends from, below the shell of a tab in `shells` (tab and process). No other agent
/// may run below that shell unless this one started it: only one of them is in front, and nothing tells which.
// ponytail: agents that a script interpreter runs (`node.exe`) are not told from other scripts, so such a one beside
// the sender does not count; read the arguments of those below the shell if that matters.
#[cfg(any(windows, test))]
fn find(pid: u32, shells: &[(usize, u32)], table: &Table, started: impl Fn(u32) -> Option<u64>) -> Option<Sender> {
    let agent = |pid: u32| {
        let name = table.get(&pid)?.1.to_lowercase();
        crate::agent_cli::detect(name.strip_suffix(".exe")?, &[]).map(|cli| cli.id)
    };
    let line = descent(pid, table, &started);
    let is_shell = |pid: &u32| shells.iter().any(|(_, shell)| shell == pid);
    let at = line.iter().position(is_shell)?;
    let shell = line[at];
    let tab = shells.iter().find(|(_, pid)| *pid == shell)?.0;
    let sender = line[..at].iter().find_map(|pid| Some((agent(*pid)?, *pid)))?;
    let is_beside = |other: u32| {
        let up = descent(other, table, &started);
        up.contains(&shell) && !up.contains(&sender.1)
    };
    let is_only_one = !table.keys().any(|pid| agent(*pid).is_some() && is_beside(*pid));
    is_only_one.then_some(Sender { tab, agent: sender })
}

/// `pid` and the processes it descends from. Windows keeps the number of a parent that ended, which another process
/// may have by now. That one `started` later, so the line ends there.
#[cfg(any(windows, test))]
fn descent(pid: u32, table: &Table, started: impl Fn(u32) -> Option<u64>) -> Vec<u32> {
    /// More than any real line has. Processes that started at the same time could lead in a circle.
    const MOST: usize = 64;
    let known = |pid: u32| Some((pid, started(pid)?));
    let up = |(pid, start): &(u32, u64)| known(table.get(pid)?.0).filter(|(_, before)| before <= start);
    std::iter::successors(known(pid), up).take(MOST).map(|(pid, _)| pid).collect()
}

/// Whether the process `pid` still runs.
#[cfg(windows)]
pub fn runs(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::STILL_ACTIVE;
    use windows_sys::Win32::System::Threading::GetExitCodeProcess;
    let mut code = 0;
    // SAFETY: an open process and room for the code.
    Open::new(pid).is_some_and(|process| unsafe { GetExitCodeProcess(process.0, &raw mut code) } != 0 && code == STILL_ACTIVE as u32)
}

/// When the process `pid` started, in the system's own unit.
#[cfg(windows)]
fn started(pid: u32) -> Option<u64> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetProcessTimes;
    let process = Open::new(pid)?;
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let [mut start, mut end, mut kernel, mut user] = [zero; 4];
    // SAFETY: an open process and room for the four times.
    let got = unsafe { GetProcessTimes(process.0, &raw mut start, &raw mut end, &raw mut kernel, &raw mut user) };
    (got != 0).then_some((u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime))
}

/// The arguments the process `pid` was started with, its program first.
#[cfg(windows)]
pub fn args(pid: u32) -> Option<Vec<String>> {
    use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
    use windows_sys::Win32::Foundation::{LocalFree, UNICODE_STRING};
    use windows_sys::Win32::UI::Shell::CommandLineToArgvW;
    /// The system's limit for a command line is 64 KiB. Its text follows a `UNICODE_STRING` that points to it.
    const ROOM: usize = 72 * 1024;
    let process = Open::new(pid)?;
    // Aligned for the `UNICODE_STRING`.
    let mut buffer = vec![0u64; ROOM / 8];
    let size = u32::try_from(ROOM).ok()?;
    let mut got = 0;
    // SAFETY: the buffer is as long as the call is told, and the text it points to is inside it.
    let mut line = unsafe {
        let into = buffer.as_mut_ptr().cast();
        if NtQueryInformationProcess(process.0, ProcessCommandLineInformation, into, size, &raw mut got) < 0 {
            return None;
        }
        let text = &*buffer.as_ptr().cast::<UNICODE_STRING>();
        // For an empty line `CommandLineToArgvW` names this program instead.
        if text.Buffer.is_null() || text.Length == 0 {
            return None;
        }
        std::slice::from_raw_parts(text.Buffer, usize::from(text.Length) / 2).to_vec()
    };
    line.push(0);
    let mut count = 0;
    // SAFETY: the line ends with a zero, and so does each of the `count` arguments. The list is freed once.
    unsafe {
        let list = CommandLineToArgvW(line.as_ptr(), &raw mut count);
        if list.is_null() {
            return None;
        }
        let words = (0..usize::try_from(count).unwrap_or_default()).map(|i| {
            let word = *list.add(i);
            let len = (0..).take_while(|n| *word.add(*n) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(word, len))
        });
        let words = words.collect();
        LocalFree(list.cast());
        Some(words)
    }
}

#[cfg(windows)]
fn processes() -> Table {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    let mut table = Table::new();
    // SAFETY: the snapshot is checked and closed here; the entry's size is set as the API asks.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
            return table;
        }
        let mut entry =
            PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &raw mut entry) != 0;
        while more {
            let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            table.insert(entry.th32ProcessID, (entry.th32ParentProcessID, name));
            more = Process32NextW(snapshot, &raw mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    table
}

/// The process that opened the local connection `stream`.
#[cfg(windows)]
fn tcp_peer_pid(stream: &std::net::TcpStream) -> Option<u32> {
    use std::net::{SocketAddr, SocketAddrV4};
    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_CONNECTIONS,
    };
    use windows_sys::Win32::Networking::WinSock::AF_INET;
    let (SocketAddr::V4(peer), SocketAddr::V4(own)) = (stream.peer_addr().ok()?, stream.local_addr().ok()?) else {
        return None;
    };
    const ROW: usize = std::mem::size_of::<MIB_TCPROW_OWNER_PID>() / 4;
    // The count of the rows, then the rows. Connections can be added between two calls.
    let mut table: Vec<u32> = Vec::new();
    loop {
        let mut size = u32::try_from(table.len() * 4).ok()?;
        let into = table.as_mut_ptr().cast();
        // SAFETY: the buffer is as long as the call is told; an empty one only asks for the size.
        let done = unsafe {
            GetExtendedTcpTable(into, &raw mut size, 0, AF_INET.into(), TCP_TABLE_OWNER_PID_CONNECTIONS, 0)
        };
        match done {
            NO_ERROR if !table.is_empty() => break,
            NO_ERROR | ERROR_INSUFFICIENT_BUFFER => table.resize(size as usize / 4 + 64, 0),
            _ => return None,
        }
    }
    let (count, rows) = table.split_first()?;
    // Address and port as the network has them, the port in the lower half.
    let is = |at: SocketAddrV4, ip: u32, port: u32| {
        u32::from_ne_bytes(at.ip().octets()) == ip && at.port().to_be() == (port & 0xFFFF) as u16
    };
    // The row of the other end: its own address, then this end's.
    rows.as_chunks::<ROW>().0.iter().take(*count as usize).find_map(|&[_, ip, port, to, to_port, pid]| {
        (is(peer, ip, port) && is(own, to, to_port)).then_some(pid)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (process, what started it, name, start). Tab 1 has the shell 10, tab 2 the shell 11.
    type Row = (u32, u32, &'static str, u64);
    const SHELLS: [(usize, u32); 2] = [(1, 10), (2, 11)];
    /// npm's script in the shell runs Claude Code, whose shell runs the hook 50 that asks.
    const SESSION: [Row; 6] = [
        (10, 1, "pwsh.exe", 100),
        (11, 1, "pwsh.exe", 100),
        (20, 10, "cmd.exe", 200),
        (30, 20, "Claude.exe", 210),
        (40, 30, "bash.exe", 300),
        (50, 40, "cozzle-cli.exe", 310),
    ];

    /// Who sent it, when `asks` asks and `more` runs too. A row of `more` replaces one with the same number, and the
    /// start of 0 is one that the system does not tell.
    fn sent(asks: u32, more: &[Row]) -> Option<(usize, u32)> {
        let rows: HashMap<u32, Row> = SESSION.iter().chain(more).map(|row| (row.0, *row)).collect();
        let table = rows.values().map(|row| (row.0, (row.1, row.2.to_owned()))).collect();
        let started = |pid| rows.get(&pid).map(|row| row.3).filter(|start| *start > 0);
        let sender = find(asks, &SHELLS, &table, started)?;
        assert_eq!(sender.agent.0, crate::agent_cli::CLAUDE);
        Some((sender.tab, sender.agent.1))
    }

    #[test]
    fn the_sender_is_the_agent_between_the_shell_and_what_asks() {
        assert_eq!(sent(50, &[]), Some((1, 30)));
        // What it started itself does not matter: an MCP server, or another Claude Code as a command.
        assert_eq!(sent(50, &[(70, 30, "node.exe", 330), (60, 40, "claude.exe", 320)]), Some((1, 30)));
        // A dev server beside it, and Claude Code in the other tab.
        assert_eq!(sent(50, &[(70, 10, "node.exe", 150), (31, 11, "claude.exe", 210)]), Some((1, 30)));
        // Typed at a prompt, or no process that runs.
        assert_eq!(sent(80, &[(80, 10, "cozzle.exe", 400)]), None);
        assert_eq!(sent(99, &[]), None);
    }

    #[test]
    fn an_agent_that_is_not_surely_the_one_of_its_terminal_is_no_sender() {
        // One started by another, whichever of them asks to run without prompts.
        assert_eq!(sent(80, &[(60, 40, "claude.exe", 320), (80, 60, "cozzle.exe", 330)]), None);
        // Two below one shell: Claude Code twice, or another agent.
        for name in ["claude.exe", "codex.exe"] {
            assert_eq!(sent(50, &[(60, 10, name, 320)]), None, "{name}");
        }
        // Not below the shell of a tab: what started it ended.
        assert_eq!(sent(50, &[(30, 19, "claude.exe", 210)]), None);
    }

    #[test]
    fn a_number_that_was_used_before_leads_nowhere() {
        // What started the hook, Claude Code or the script ended, and another process has its number now. Or the
        // system does not tell when it started.
        for start in [900, 0] {
            for (pid, by, name) in [(40, 30, "bash.exe"), (30, 20, "claude.exe"), (20, 10, "cmd.exe"), (10, 1, "pwsh.exe")] {
                assert_eq!(sent(50, &[(pid, by, name, start)]), None, "{name} {start}");
            }
        }
        // An older Claude Code that only seems to be below the shell is not beside this one.
        assert_eq!(sent(50, &[(60, 10, "claude.exe", 50)]), Some((1, 30)));
        // Numbers that lead in a circle end.
        assert_eq!(sent(50, &[(10, 50, "pwsh.exe", 310), (20, 10, "a", 310), (30, 20, "b", 310), (40, 30, "c", 310)]), None);
    }

    #[cfg(windows)]
    #[test]
    fn arguments_stay_apart_on_windows() {
        use std::os::windows::process::CommandExt as _;
        let mut child = std::process::Command::new("cmd");
        child.args(["/d", "/k", "rem"]).raw_arg(r#""a b" "{\"c\": \"d e\"}" --f="g h" 한글"#);
        let mut child = child.stdin(std::process::Stdio::piped()).spawn().unwrap();
        let got = args(child.id());
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(got.unwrap(), ["cmd", "/d", "/k", "rem", "a b", r#"{"c": "d e"}"#, "--f=g h", "한글"]);
        assert!(args(u32::MAX).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn a_connection_names_its_process() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (_first, _second) = (std::net::TcpStream::connect(address).unwrap(), std::net::TcpStream::connect(address).unwrap());
        let (server, _) = listener.accept().unwrap();
        let me = std::process::id();
        assert_eq!(tcp_peer_pid(&server), Some(me));
        let (table, parent) = (processes(), crate::ssh_peer::proc(me).unwrap().ppid);
        assert_eq!(table[&me].0, parent);
        let own = std::env::current_exe().unwrap();
        assert_eq!(table[&me].1, own.file_name().unwrap().to_string_lossy());
        assert_eq!(descent(me, &table, started).first(), Some(&me));
        assert!(of(&server).is_none(), "a test is no agent");
        let mut child = std::process::Command::new("cmd").args(["/d", "/c", "exit"]).spawn().unwrap();
        child.wait().unwrap();
        assert!(runs(me) && !runs(child.id()), "one that ended, whose handle is still open");
    }
}
